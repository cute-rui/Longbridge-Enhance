// Runs in GitHub Actions only. CI rehearsals never have access to the release environment.
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, generateKeyPairSync, verify } from "node:crypto";
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [mode] = process.argv.slice(2);
const config = JSON.parse(readFileSync("nsh.json", "utf8"));
const version = config.version;
const repo = "cute-rui/Longbridge-Enhance";
const tag = "v" + version;
const base = "https://github.com/" + repo + "/releases/download/" + tag;
const stem = "Longbridge-Enhance-" + version + "-";
const targets = ["linux-x86_64", "macos-x86_64", "macos-aarch64", "windows-x86_64"];
const archives = targets.map(t => stem + t + (t.startsWith("windows") ? ".zip" : ".tar.gz"));
const files = [...archives, stem + "windows-x86_64-setup.exe"];
const notes = readFileSync("RELEASE.md", "utf8").trim();
const entries = [...files, "latest.json", "latest.json.sig"];

function requireThat(ok: unknown, reason: string) {
  if (!ok) throw new Error(reason);
}

function sameFiles(have: string[], need: string[]) {
  requireThat([...have].sort().join("\n") === [...need].sort().join("\n"), "Unexpected or missing release entries");
}

function hash(file: string) {
  const path = join("dist", file);
  const stat = lstatSync(path);
  requireThat(stat.isFile() && stat.size > 0, "Empty or unsafe file");
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function verifyFeed() {
  const feed = readFileSync("dist/latest.json");
  const sig = Buffer.from(readFileSync("dist/latest.json.sig", "utf8").trim(), "base64");
  const key = createPublicKey({format:"jwk", key:{
    kty:"OKP", crv:"Ed25519", x:Buffer.from(config.updater.publicKey,"base64").toString("base64url")
  }});
  // Match the domain separator of nsh-updater 0.10.1.
  const framed = Buffer.concat([Buffer.from("nsh-updater-manifest\0"), feed]);
  requireThat(verify(null, framed, key, sig), "Manifest signature rejected");
  const manifest = JSON.parse(feed.toString("utf8"));
  requireThat(manifest.id === config.id && manifest.version === version &&
    manifest.notes.trim() === notes, "Release metadata mismatch");
  sameFiles(Object.keys(manifest.platforms), targets);
  targets.forEach((target, i) => {
    const file = archives[i];
    const item = manifest.platforms[target];
    requireThat(item.url === base + "/" + file && item.sha256 === hash(file) &&
      item.size === lstatSync("dist/" + file).size, "Invalid platform archive: " + target);
  });
}

function prepare(rehearsal: boolean) {
  sameFiles(readdirSync("dist"), files);
  for (const file of files) hash(file);
  const temp = mkdtempSync(join(tmpdir(), "enhance-"));
  try {
    let key = process.env.NSH_UPDATE_KEY;
    delete process.env.NSH_UPDATE_KEY;
    if (rehearsal) {
      requireThat(!key, "Unexpected production key in rehearsal");
      const pair = generateKeyPairSync("ed25519");
      key = Buffer.from(pair.privateKey.export({format:"jwk"}).d!, "base64url").toString("base64");
      config.updater.publicKey = Buffer.from(pair.publicKey.export({format:"jwk"}).x!, "base64url").toString("base64");
      writeFileSync(join(temp, "nsh.json"), JSON.stringify(config));
      writeFileSync(join(temp, "App.tsx"), "// synthetic manifest entry\n");
    }
    if (!key) throw new Error("No signing key");
    const path = join(temp, "manifest.secret");
    writeFileSync(path, key, {mode:0o600});
    execFileSync("nsh", ["update-manifest", ...archives.map(f => "dist/" + f),
      "--entry", rehearsal ? join(temp,"App.tsx") : "App.tsx", "--out", "dist",
      "--notes", "RELEASE.md", "--base-url", base, "--key", path], {stdio:"inherit"});
  } finally {
    rmSync(temp, {recursive:true,force:true});
  }
  verifyFeed();
  sameFiles(readdirSync("dist"), entries);
  writeFileSync("dist/SHA256SUMS.txt",entries.map(f => hash(f) + "  " + f + "\n").join(""));
  console.log("Signed manifest and all four desktop archives verified.");
}

function github(...args:string[]) {
  return execFileSync("gh",args,{encoding:"utf8"}).trim();
}

function publish() {
  verifyFeed();
  const all = [...entries,"SHA256SUMS.txt"];
  sameFiles(readdirSync("dist"), all);
  const releases = JSON.parse(github("api","repos/"+repo+"/releases?per_page=100"));
  const existing = releases.find((r:any) => r.tag_name === tag);
  const latest = releases.find((r:any) => !r.draft && !r.prerelease);
  if (latest) {
    const previous = latest.tag_name.slice(1).split(".").map(Number);
    const next = version.split(".").map(Number);
    const difference = next.findIndex((x:number,i:number) => x !== previous[i]);
    requireThat(difference >= 0 && next[difference] > previous[difference], "Version must increase");
  }
  if (existing) {
    requireThat(existing.draft && existing.target_commitish === process.env.GITHUB_SHA,
      "Cannot overwrite an existing release");
  } else {
    github("release","create",tag,"--repo",repo,"--draft","--verify-tag",
      "--target",process.env.GITHUB_SHA!,"--title","Longbridge Enhance "+tag,"--notes-file","RELEASE.md");
  }
  github("release","upload",tag,"--repo",repo,"--clobber",...all.map(f => "dist/" + f));
  const draft = JSON.parse(github("api","repos/"+repo+"/releases?per_page=100")).find((r:any) => r.tag_name === tag);
  requireThat(draft?.draft, "Missing draft");
  sameFiles(draft.assets.map((a:any) => a.name),all);
  for (const asset of draft.assets) {
    requireThat(asset.state === "uploaded" && asset.digest === "sha256:" + hash(asset.name), "Remote asset mismatch");
  }
  github("api","--method","PATCH","repos/"+repo+"/releases/"+draft.id,"-F","draft=false","-f","make_latest=true");
  console.log("Published " + tag);
}

requireThat(process.env.GITHUB_ACTIONS === "true" && config.updater.github === repo &&
  /^\d+\.\d+\.\d+$/.test(version) && notes.startsWith("# Longbridge Enhance " + tag + "\n"),
  "Invalid release configuration");
if (mode !== "rehearse" && mode !== "fixture") {
  requireThat(process.env.GITHUB_REF === "refs/tags/" + tag && process.env.GITHUB_REPOSITORY === repo,
    "Only matching release tags in the upstream repository may publish");
}
switch (mode) {
  case "fixture": {
    mkdirSync("dist");
    files.forEach(file => writeFileSync("dist/" + file, "synthetic " + file));
    prepare(true);
    writeFileSync("dist/" + archives[0], "damaged");
    let refused = false;
    try { verifyFeed(); } catch { refused = true; }
    requireThat(refused, "Modified archive accepted");
    break;
  }
  case "rehearse": prepare(true); break;
  case "sign": prepare(false); break;
  case "publish": publish(); break;
  default: throw new Error("Unknown release mode");
}
