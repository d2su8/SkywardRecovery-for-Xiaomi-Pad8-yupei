适用于国行小米 14 Ultra（`aurora`），基于 Skyward 0.6.1 和 OS4.0.2.0.XNACNXM（Android 17）。仅供已解锁 bootloader 的对应机型使用。其他地区和系统版本尚未验证。

- 集成可选的 Recovery 启动密码，改善验证成功到主界面之间的黑屏等待。
- 修复 WLAN 模块加载、KeyMint 启动和 Android 用户存储解密时的 Weaver 等待。保留原有 USB 外接存储只读行为。
- 真机测试版已验证启动密码、WLAN 和系统锁屏密码输错后再次解密。发布镜像由 Actions 从相同运行时代码重新构建。

**安装前**请备份重要数据与原厂 recovery。下载 Xiaomi 14 Ultra (aurora) 的 ZIP，用 `SHA256SUMS` 校验，解压后使用其中的 IMG。ZIP 仅用于压缩分发。构建来源和 IMG 校验值见 `PROVENANCE.json`。

**安全说明**　Recovery 密码和 Android 锁屏密码独立。为保留救援能力，锁记录读取失败时仍会继续启动。进入 Recovery 后默认 ADB 提供 root 权限，按需在设置中关闭。内置更新指向上游，更新本分支请使用本仓库的 aurora 发布包。
