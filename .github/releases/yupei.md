小米 Pad 8（`yupei`）适配预发布版，基于 [Kirklin 的 Skyward 0.6.1](https://github.com/kirklin/skyward/tree/v0.6.1)。固件基线为 HyperOS OS4.0.12.0.XPZCNXM（Android 17）。

- 保留平板双栏界面、SSC 自动旋转、Android 17 QTEE Weaver 和 WCN7750 WLAN 适配。平板界面已接入上游的 15 种语言。
- 采用上游双栏导航，支持多点触控输入、记住 WLAN 网络、断点续传、备份命名和备注，并检查 Skyward 镜像的设备型号。
- 0.6.1 尚未在 Pad 8 实机验证。旧版截图和测试记录仅供参考。

下载包含 `yupei` 的镜像 ZIP，用 `SHA256SUMS` 校验后解压。刷入前请备份当前 Recovery，并检查实际活动槽位。发布附件由 GitHub Actions 独立构建，确切的构建提交和镜像校验值见 `PROVENANCE.json`。

---

Xiaomi Pad 8 (`yupei`) prerelease based on [Skyward 0.6.1 by Kirklin](https://github.com/kirklin/skyward/tree/v0.6.1) and HyperOS OS4.0.12.0.XPZCNXM (Android 17). This version pairs upstream split navigation and multi-touch typing with Pad 8 rotation. It also adds saved WLAN networks, resumable downloads, backup names and notes, and device checks for Skyward images.

Version 0.6.1 has not been tested on a physical Pad 8. The release assets are rebuilt in GitHub Actions. Verify `SHA256SUMS` and see `PROVENANCE.json` for the exact build source and image checksum.
