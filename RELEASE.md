# Longbridge Enhance v0.2.0

新增 Windows、macOS 和 Linux 桌面版。可在「连接与备份」检查 GitHub 稳定版，选择立即重启安装或退出时安装。应用会验证更新清单签名和安装包摘要。

- Windows x64 可运行 setup.exe 或解压 zip。v0.1.0 用户请先备份，退出旧版后手动安装本版，原账户库和系统凭据继续使用。
- Apple Silicon 选择 macos-aarch64，Intel Mac 选择 macos-x86_64。解压后将应用移至可写的「应用程序」目录。支持 macOS 14 及以上。
- Linux x64 选择 linux-x86_64，在 Ubuntu 24.04 或兼容桌面环境解压到用户目录，启动 LongbridgeEnhance。需要 GTK 4.14 和可用的 Secret Service。

本版是稳定更新通道中的预览软件。Windows 未做商业代码签名，macOS 使用临时签名且未经 Apple 公证，系统可能阻止首次运行。手动下载请核对 SHA256SUMS.txt。演示工作区只含合成数据，应用不执行真实交易。
