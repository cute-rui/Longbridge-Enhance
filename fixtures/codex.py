"""A synthetic, offline peer. Fail if the wire protocol carries any local holdings."""
import json
import sys

features = dict.fromkeys(sys.argv[1:], False)
thread = "synthetic-thread"
turn = "synthetic-turn"


def send(message):
    print(json.dumps(message), flush=True)


def event(method, **fields):
    send(dict(method=method, params=dict(threadId=thread, turnId=turn, **fields)))


for line in sys.stdin:
    if "DEMO.US" in line or '"basis"' in line or '"units"' in line:
        sys.exit(2)
    request = json.loads(line)
    method = request.get("method")
    if method == "initialized":
        continue
    result = {}
    if method == "account/read":
        result = {"account": {"type": "chatgpt"}}
    elif method == "account/rateLimits/read":
        result = {"rateLimits": {"primary": {"usedPercent": 10}}}
    elif method == "model/list":
        result = {"data": [{"id": "demo"}]}
    elif method == "config/read":
        result = {"config": {
            "sandbox_mode": "read-only", "approval_policy": "never",
            "web_search": "disabled", "model_provider": "openai", "features": features
        }}
    elif method == "mcpServerStatus/list":
        result = {"data": []}
    elif method == "thread/start":
        if request["params"].get("sandbox") != "read-only":
            sys.exit(3)
        result = {
            "thread": {"id": thread, "ephemeral": True}, "model": "demo", "modelProvider": "openai",
            "approvalPolicy": "never", "sandbox": {"type": "readOnly", "networkAccess": False}
        }
    elif method == "turn/start":
        send({"id": request["id"], "result": {"turn": {"id": turn}}})
        send({"id": 1234, "method": "item/tool/call", "params": {
            "threadId": thread, "turnId": turn, "tool": "portfolio_summary", "arguments": {}
        }})
        continue
    elif method is None:
        payload = json.loads(request["result"]["contentItems"][0]["text"])
        if request["id"] != 1234 or list(payload["data"]) != ["largest_weight_floor_pct"]:
            sys.exit(4)
        event("item/agentMessage/delta", delta="partial")
        report = {"snapshot": payload["snapshot"], "blocks": [{
            "dataset": "portfolio.summary", "component": "metric", "kind": "FACT", "comment": ""
        }]}
        event("item/completed", item={"type": "agentMessage", "text": json.dumps(report)})
        event("turn/completed", turn={"id": turn, "status": "completed"})
        continue
    elif method != "initialize":
        sys.exit(5)
    send({"id": request["id"], "result": result})
