import { cleanup, keymap, openUrl, platform, signal, Storage, Text, View } from "nsh";
import { checkForUpdate, downloadUpdate, installAndRestart, installOnQuit, shellInfo } from "nsh/updater";
import { Desk } from "enhance-native";
import { Action } from "./controls";
import { initial, UpdateController, type UpdateState } from "./update-controller";

const STORE = "desktop-update-v1";
const releases = "https://github.com/cute-rui/Longbridge-Enhance/releases/tag/";

export const system = platform.os === "macos"
  ? {name:"macOS", folder:"应用程序支持目录", keys:"钥匙串", help:"请解锁登录钥匙串并允许应用访问原凭据。"}
  : platform.os === "linux"
  ? {name:"Linux", folder:"XDG 数据目录", keys:"Secret Service", help:"请安装并解锁兼容 Secret Service 的密钥环，确认桌面 D-Bus 会话可用。"}
  : {name:"Windows", folder:"本地应用数据目录", keys:"凭据管理器", help:"请检查 Windows 凭据管理器中原有的应用凭据。"};

// Keep the controller alive across navigation and account switches.
export function desktopUpdates(showSettings: () => void) {
  const info = JSON.parse(Desk.distribution());
  const version = shellInfo().version;
  const state = signal<UpdateState>(initial);
  const controller = new UpdateController({
    load: () => Storage.getItem(STORE),
    save: value => Storage.setItem(STORE,value),
    check: () => checkForUpdate({locale:"zh-CN"}),
    download: (progress,signal) => downloadUpdate(progress,{signal}),
    install: onQuit => onQuit ? installOnQuit() : installAndRestart(),
    openRelease: async tag => (await openUrl(releases + tag)).opened
  }, value => state.set(value));

  const unbind = keymap.bind("mod+shift+i", showSettings, {when:"notEditing"});
  const start = setTimeout(() => { void controller.start(!!version && !info.isolated); }, 0);
  cleanup(() => { clearTimeout(start); unbind(); controller.dispose(); });
  return {controller, state, version:version ?? info.version, arch:info.arch === "aarch64" ? "ARM64" : "x64"};
}

export function Updates(p:{updates:ReturnType<typeof desktopUpdates>; busy:boolean}) {
  const {controller: actions, state} = p.updates;
  const phase = () => state().phase;
  return <View class="rounded-xl bg-white p-5 gap-2">
    <View class="flex-row items-center justify-between">
      <Text class="text-lg text-[#102f3c] font-semibold">版本与更新</Text>
      <Text class="text-xs text-[#637885]">{platform.os === "macos" ? "⌘ ⇧ I" : "Ctrl + Shift + I"}</Text>
    </View>
    <Text class="text-sm text-[#42576a]">{"v" + p.updates.version + "   ·   " + system.name + " " + p.updates.arch + "   ·   GitHub Releases 稳定版"}</Text>
    <If when={phase() !== "unavailable"}>
      <View class="flex-row items-center">
        <If when={["idle","current","available"].includes(phase())}>
          <Action label="检查更新" active run={() => actions.check()}/>
        </If>
        <Action label={state().auto ? "✓ 启动时每日检查一次" : "已关闭自动检查"} run={() => actions.toggle()}/>
      </View>
      <Text class="text-xs text-[#637885]">检查更新会访问 GitHub，不附带账户或投资数据。确认后才下载。</Text>
    </If>
    <If when={!!state().release}>
      <Text class="font-semibold text-[#006356]">{"新版本  v" + state().release?.version}</Text>
      <If when={!!state().release?.notes}>
        <Text class="text-sm text-[#42576a]">{state().release?.notes?.slice(0,1800) ?? ""}</Text>
      </If>
    </If>
    <If when={!!state().message}><Text class="text-sm text-[#42576a]">{state().message}</Text></If>
    <If when={state().storageError}><Text class="text-sm text-[#98601f]">更新设置读写失败。请检查应用数据目录的访问权限。</Text></If>
    <If when={phase() === "available"}>
      <View class="flex-row items-center flex-wrap">
        <If when={!!state().release?.canInstall}><Action label="下载更新" active run={() => actions.download()}/></If>
        <Action label="打开发布页" run={() => actions.open()}/>
        <Action label="跳过此版本" run={() => actions.dismiss(true)}/>
        <Action label="稍后提醒" run={() => actions.dismiss(false)}/>
      </View>
    </If>
    <If when={phase() === "downloading"}>
      <View class="flex-row items-center justify-between">
        <Text class="font-semibold text-[#006356]">{state().progress}</Text>
        <Action label="取消下载" run={() => actions.cancel()}/>
      </View>
    </If>
    <If when={phase() === "ready"}>
      <View class="flex-row items-center">
        <If when={!p.busy} else={<Text class="text-sm text-[#98601f]">请等分析结束或先中断分析。</Text>}>
          <Action label="立即安装并重启" active run={() => actions.install(false)}/>
        </If>
        <Action label="退出时安装" run={() => actions.install(true)}/>
      </View>
    </If>
  </View>;
}
