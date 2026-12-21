import test from "node:test";
import assert from "node:assert/strict";
import { UpdateController, initial, type UpdateService } from "../ui/update-controller.ts";

function fixture(overrides: Partial<UpdateService> = {}) {
  let saved: string | null = null;
  let requests = 0;
  let installs: boolean[] = [];
  let state = initial;
  const service: UpdateService = {
    load: async () => saved,
    save: async s => { saved = s; },
    check: async () => { requests++; return {version:"0.3.0", canInstall:true}; },
    download: async progress => { progress({received:4, total:8}); },
    install: async onQuit => { installs.push(onQuit); },
    openRelease: async () => true,
    ...overrides
  };
  return {
    create: () => new UpdateController(service, s => { state = s; }),
    state: () => state,
    requests: () => requests,
    installs, service
  };
}

test("isolated mode, daily deduplication, skipped version and manual override", async () => {
  const f = fixture();
  await f.create().start(false);
  assert.equal(f.requests(), 0);
  const app = f.create();
  await app.start(true);
  assert.equal(f.state().phase, "available");
  await app.dismiss(true);
  const next = f.create();
  await next.start(true);
  assert.equal(f.requests(), 1);
  const settings = JSON.parse((await f.service.load())!);
  await f.service.save(JSON.stringify({...settings, checked:"previous"}));
  const day = f.create();
  await day.start(true);
  assert.equal(f.requests(), 2);
  assert.equal(f.state().phase, "idle");
  await day.check();
  assert.equal(f.state().phase, "available");
  await day.toggle();
  await day.dismiss(false);
  await f.service.save(JSON.stringify({...JSON.parse((await f.service.load())!),checked:"previous"}));
  await f.create().start(true);
  assert.equal(f.requests(), 3);
});

test("interrupted, failed and successful transfers need explicit installation", async () => {
  const f = fixture({download: async (progress,signal) => {
    progress({received:3,total:4});
    return new Promise<void>((_,reject) => signal.addEventListener("abort",()=>reject(new Error())));
  }});
  const app = f.create();
  await app.start(true);
  const pending = app.download();
  assert.equal(f.state().progress,"75%");
  app.cancel();
  await pending;
  await app.install(true);
  assert.equal(f.installs.length,0);
  f.service.download = async () => { throw new Error("synthetic integrity failure"); };
  await app.download();
  assert.equal(f.state().phase,"available");
  f.service.download = async () => {};
  await app.download();
  assert.equal(f.state().phase,"ready");
  await app.check();
  assert.equal(f.requests(),1);
  await app.install(true);
  await app.install(false);
  assert.deepEqual(f.installs,[true]);
});

test("read-only installation, unavailable feed and stable release filtering", async () => {
  let tag = "";
  const f = fixture({
    check: async () => { throw new Error("unreachable"); },
    openRelease: async t => {tag = t; return true;}
  });
  const app = f.create();
  await app.start(true);
  assert.equal(f.state().phase,"idle");
  f.service.check = async () => ({version:"1.0.0-rc.1",canInstall:true});
  await app.check();
  assert.equal(f.state().phase,"idle");
  f.service.check = async () => ({version:"1.0.0",canInstall:false});
  await app.check();
  await app.download();
  await app.open();
  assert.equal(tag,"v1.0.0");
  assert.equal(f.state().phase,"available");
  f.service.check = async () => null;
  await app.check();
  assert.equal(f.state().phase,"current");
});

test("inaccessible preferences and installation failures do not bypass consent", async () => {
  const f = fixture({
    load: async () => {throw new Error();},
    save: async () => {throw new Error();},
    install: async () => {throw new Error();}
  });
  const app=f.create();
  await app.start(true);
  assert.equal(f.requests(),0);
  await app.check();
  assert.equal(f.state().storageError,true);
  await app.download();
  await app.install(false);
  assert.equal(f.state().phase,"available");
});
