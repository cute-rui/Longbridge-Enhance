// This controller only receives version metadata. It has no access to a workspace.
export type Release = { version: string; notes?: string | null; canInstall: boolean };
type Phase = "idle" | "checking" | "current" | "available" | "downloading" |
  "ready" | "installing" | "pending" | "unavailable";
type Settings = { auto: boolean; checked: string; skip: string };
type Progress = { received: number; total?: number | null };
export type UpdateState = {
  phase: Phase;
  release?: Release;
  auto: boolean;
  progress: string;
  message: string;
  storageError: boolean;
};

export type UpdateService = {
  load: () => Promise<string | null>;
  save: (content: string) => Promise<void>;
  check: () => Promise<Release | null>;
  download: (progress: (item: Progress) => void, signal: AbortSignal) => Promise<void>;
  install: (onQuit: boolean) => Promise<void>;
  openRelease: (tag: string) => Promise<boolean>;
};

function today() {
  const now = new Date();
  return [now.getFullYear(), now.getMonth() + 1, now.getDate()].join("-");
}

export const initial: UpdateState = {
  phase: "idle", auto: true, progress: "", message: "", storageError: false
};

export class UpdateController {
  private settings: Settings = { auto: true, checked: "", skip: "" };
  private state = initial;
  private transfer?: AbortController;
  private stopped = false;
  private initialized = false;
  private writes = Promise.resolve();

  private service: UpdateService;
  private notify: (s: UpdateState) => void;

  constructor(service: UpdateService, notify: (s: UpdateState) => void) {
    this.service = service;
    this.notify = notify;
  }

  private show(change: Partial<UpdateState>) {
    this.state = { ...this.state, ...change };
    if (!this.stopped) this.notify(this.state);
  }

  private async save() {
    const value = JSON.stringify(this.settings);
    this.writes = this.writes.then(() => this.service.save(value))
      .then(() => this.show({storageError:false}), () => this.show({storageError:true}));
    await this.writes;
  }

  async start(packaged: boolean) {
    if (!packaged) {
      this.show({ phase: "unavailable", message: "当前为开发或隔离环境，不连接更新服务。" });
      return;
    }
    try {
      const raw = await this.service.load();
      if (raw) {
        const saved = JSON.parse(raw);
        if (typeof saved.auto !== "boolean" || typeof saved.checked !== "string" ||
            typeof saved.skip !== "string") throw new Error();
        this.settings = saved;
      }
    } catch {
      // If the stored opt-out can't be read, require an explicit request.
      this.settings.auto = false;
      this.show({storageError:true});
    }
    this.initialized = true;
    this.show({auto:this.settings.auto});
    if (this.settings.auto && this.settings.checked !== today()) await this.check(false);
  }

  async toggle() {
    if (!this.initialized) return;
    this.settings.auto = !this.settings.auto;
    this.show({auto:this.settings.auto});
    await this.save();
  }

  async check(manual = true) {
    if (!this.initialized || this.stopped ||
        !["idle","current","available"].includes(this.state.phase)) return;
    this.show({phase:"checking", release:undefined, message:"正在检查更新…"});
    this.settings.checked = today();
    await this.save();
    if (this.stopped) return;
    try {
      const release = await this.service.check();
      if (!release) {
        this.show({phase:"current", message:"已是最新稳定版。"});
      } else if (!/^\d+\.\d+\.\d+$/.test(release.version)) {
        this.show({phase:"idle",message:"仅接受正式发布的稳定版本。"});
      } else if (!manual && release.version === this.settings.skip) {
        this.show({phase:"idle",message:"已跳过 v"+release.version+"，手动检查可再次查看。"});
      } else {
        this.show({phase:"available",release,message:release.canInstall ? "" :
          "安装位置不可写，请到 GitHub Releases 下载并手动安装。"});
      }
    } catch {
      this.show({phase:"idle",message:"更新源暂不可用或签名未通过验证。请稍后重新检查。"});
    }
  }

  async dismiss(skip: boolean) {
    const release = this.state.release;
    if (this.state.phase !== "available" || !release) return;
    this.settings.skip = skip ? release.version : "";
    this.show({phase:"idle",release:undefined,message:skip ? "已跳过此版本，仍可手动检查。" : "已暂缓提醒。"});
    await this.save();
  }

  async open() {
    const release = this.state.release;
    if (!release || this.state.phase !== "available") return;
    try {
      if (await this.service.openRelease("v"+release.version)) return;
    } catch {}
    this.show({message:"无法打开浏览器，请访问项目的 GitHub Releases。"});
  }

  async download() {
    if (this.state.phase !== "available" || !this.state.release?.canInstall) return;
    const controller = new AbortController();
    this.transfer = controller;
    this.show({phase:"downloading",message:"正在下载并校验更新包…",progress:"0%"});
    try {
      await this.service.download(({received,total}) => {
        if (controller.signal.aborted || this.transfer !== controller) return;
        const progress = total && total > 0
          ? Math.min(100,Math.floor(received * 100 / total))+"%"
          : (received / 1048576).toFixed(1)+" MB";
        if (progress !== this.state.progress) this.show({progress});
      },controller.signal);
      if (controller.signal.aborted) throw new Error();
      this.show({phase:"ready",message:"校验通过。重启前请保存未提交的编辑。"});
    } catch {
      this.show({phase:"available",message:controller.signal.aborted ?
        "已取消下载。" : "下载失败或更新包校验未通过，当前版本已保留。"});
    } finally {
      this.transfer = undefined;
    }
  }

  cancel() { this.transfer?.abort(); }

  async install(onQuit: boolean) {
    if (this.state.phase !== "ready") return;
    this.show({phase:"installing",message:"正在准备安装…"});
    try {
      await this.service.install(onQuit);
      this.show({phase:"pending",message:"已安排退出时安装。下次启动将使用新版本。"});
    } catch {
      this.show({phase:"available",message:"无法替换应用，当前版本已保留。可重试或手动安装。"});
    }
  }

  dispose() {
    this.stopped = true;
    this.cancel();
  }
}
