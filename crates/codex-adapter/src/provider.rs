//! Explicit, single-use, schema-bound API requests. There is no automatic failover path.
use super::*;
use reqwest::{redirect::Policy, Client, Url};
use tokio::sync::watch;
use zeroize::Zeroizing;

#[derive(Clone, Debug)]
pub struct Provider {
    pub name: &'static str,
    pub model: String,
    url: Url,
    vault: Option<&'static str>,
}

#[cfg(windows)]
fn secret(target: &str) -> Result<Zeroizing<String>> {
    keyring::Entry::new_with_target(target, "LongbridgeEnhance", "analysis")
        .and_then(|e| e.get_password())
        .map(Zeroizing::new)
        .map_err(|_| Error::Missing)
}

#[cfg(not(windows))]
fn secret(_: &str) -> Result<Zeroizing<String>> {
    Err(Error::Missing)
}

impl Provider {
    fn parse(name: &str, model: String, endpoint: &str) -> Option<Self> {
        if model.is_empty()
            || model.len() > 100
            || !model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-:/".contains(&c))
        {
            return None;
        }
        let url = Url::parse(endpoint).ok()?;
        if url.password().is_some()
            || !url.username().is_empty()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.path().ends_with("/chat/completions")
        {
            return None;
        }
        let (name, vault) = match name {
            "OpenAI" if url.as_str() == "https://api.openai.com/v1/chat/completions" => {
                ("OpenAI", Some("LongbridgeEnhance-OpenAI"))
            }
            "Compatible" if url.scheme() == "https" && url.host_str().is_some() => {
                ("Compatible", Some("LongbridgeEnhance-Compatible"))
            }
            "Local" if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") => {
                ("Local", None)
            }
            _ => return None,
        };
        Some(Self {
            name,
            model,
            url,
            vault,
        })
    }
    pub fn configured(name: &str) -> Option<Self> {
        let key = format!("LBE_{}", name.to_ascii_uppercase());
        let endpoint = match name {
            "OpenAI" => "https://api.openai.com/v1/chat/completions".to_string(),
            "Compatible" => std::env::var(format!("{key}_URL")).ok()?,
            "Local" => std::env::var(format!("{key}_URL"))
                .unwrap_or_else(|_| "http://127.0.0.1:11434/v1/chat/completions".into()),
            _ => return None,
        };
        Self::parse(name, std::env::var(format!("{key}_MODEL")).ok()?, &endpoint)
    }
    pub fn list() -> Vec<Value> {
        ["OpenAI","Compatible","Local"].into_iter().filter_map(Self::configured)
            .map(|p|json!({"name":p.name,"model":p.model,"origin":p.url.origin().ascii_serialization()})).collect()
    }
    fn body(&self, req: &AnalysisRequest) -> Result<Value> {
        if req.automatic {
            return Err(Error::Rejected);
        }
        Ok(json!({"model":self.model,
            "messages":[{"role":"system","content":req.instructions()},{"role":"user","content":req.prompt()}],
            "response_format":{"type":"json_schema","json_schema":{"name":"portfolio_review","strict":true,"schema":req.catalog.schema()}}
        }))
    }
    fn render(&self, req: &AnalysisRequest, data: &Value) -> Result<Value> {
        let [item] = data["choices"]
            .as_array()
            .ok_or(Error::Rejected)?
            .as_slice()
        else {
            return Err(Error::Rejected);
        };
        if item["finish_reason"] != "stop"
            || !item["message"]["tool_calls"].is_null()
            || !item["message"]["refusal"].is_null()
        {
            return Err(Error::Rejected);
        }
        let result = req
            .catalog
            .render(
                item["message"]["content"]
                    .as_str()
                    .ok_or(Error::Incompatible)?,
            )
            .map_err(|_| Error::Rejected)?;
        Ok(json!({"rendered":result,"model":self.model,"provider":self.name,"effort":"default"}))
    }
    pub async fn analyze(
        &self,
        req: &AnalysisRequest,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Value> {
        let body = self.body(req)?;
        if *cancel.borrow() {
            return Err(Error::Interrupted);
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|_| Error::Offline)?;
        let mut post = client.post(self.url.clone()).json(&body);
        if let Some(target) = self.vault {
            let key = secret(target)?;
            if key.trim().is_empty() {
                return Err(Error::Missing);
            }
            post = post.bearer_auth(key.as_str());
        }
        let send = async {
            let mut response = post.send().await.map_err(|_| Error::Offline)?;
            if !response.status().is_success() {
                return Err(Error::Rejected);
            }
            let mut received = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::Offline)? {
                if received.len() + chunk.len() > 256 * 1024 {
                    return Err(Error::Rejected);
                }
                received.extend_from_slice(&chunk);
            }
            let output = serde_json::from_slice(&received).map_err(|_| Error::Incompatible)?;
            self.render(req, &output)
        };
        tokio::select! {_=cancel.changed()=>Err(Error::Interrupted),r=send=>r}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enhance_engine::{demo, gateway::Catalog};
    #[test]
    fn no_automatic_fallback_no_endpoint_confusion_or_private_payloads() {
        let parse = |w, s| Provider::parse(w, "sample".into(), s);
        assert!(parse("Local", "http://127.0.0.1.invalid/v1/chat/completions").is_none());
        assert!(parse("Compatible", "http://example.invalid/v1/chat/completions").is_none());
        assert!(parse("OpenAI", "https://example.invalid/v1/chat/completions").is_none());
        let p = parse("Local", "http://127.0.0.1:9080/v1/chat/completions").unwrap();
        let h = demo::history();
        let mut req = AnalysisRequest {
            directory: Default::default(),
            mode: Mode::Brief,
            model: None,
            automatic: true,
            catalog: Catalog::from_view("frame", &h.snapshots[0], &json!({})),
        };
        assert_eq!(p.body(&req), Err(Error::Rejected));
        req.automatic = false;
        let body = p.body(&req).unwrap();
        assert!(body["tools"].is_null());
        assert!(!body.to_string().contains("DEMO.US"));
        let answer = json!({"snapshot":"frame","blocks":[{"dataset":"portfolio.summary","kind":"FACT","component":"metric","comment":""}]});
        let mut reply =
            json!({"choices":[{"finish_reason":"stop","message":{"content":answer.to_string()}}]});
        assert!(p.render(&req, &reply).is_ok());
        reply["choices"][0]["message"]["tool_calls"] = json!([{}]);
        assert_eq!(p.render(&req, &reply), Err(Error::Rejected));
    }
}
