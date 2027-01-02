# X-Ptera

**X-Ptera** 是面向 **机械革命 · 翼龙 16X（Mechrevo YiLong 16X）** 系列笔记本的开源跨平台硬件控制中心，支持 **Windows** 与 **Linux**。

基于 **纯 Rust 一体化单进程架构（`cpui` CPU 软渲染引擎）** 构建，无 FFI、无 Qt/WebView 依赖、无需 GPU 上下文常驻，后台驻留不唤醒独显；在 Linux 端通过 DKMS 内核驱动原生融入系统电源档位与传感器生态。

---

## 核心功能

- **性能调度与散热**
  - 四档性能模式切换（静音 / 均衡 / 狂暴 / 自定义），自动遵循插拔电安全策略
  - 一键强冷（双风扇全速散热）
  - 交互式 10 档 CPU / GPU 自定义风扇曲线编辑器与风扇响应灵敏度（默认 / 灵敏 / 平缓）
  - 自定义模式下调节 CPU 功耗墙（`SPL` / `sPPT` / `fPPT`）与 `TjMax` 温度墙，自动联动防越界
- **实时监控**
  - CPU 温度、实时功耗、频率与占用率（Windows 非管理员 PDH Energy Meter，Linux RAPL / hwmon / cpufreq）
  - GPU 温度、双风扇转速、实时温度曲线与电池状态监控
  - NVIDIA 独显实时功耗、动态 TGP 上限、核心/显存频率与占用率（混合模式下不唤醒休眠独显）
- **键盘 RGB 灯效**
  - 完整适配翼龙 16X 单区 RGB 键盘（`常亮 / 呼吸 / 渐变 / 渐变呼吸`）
  - 亮度调节、预设调色板与自定义 RGB、一键同步界面主题色
  - 6 档空闲自动熄灭定时（永不 / 20 秒 / 1 分钟 / 30 分钟 / 1 小时 / 3 小时），直接固化至键盘 Flash
- **设备与电源管理**
  - 硬件显卡输出模式切换（混合输出 / 独显直连 / 仅核显）
  - 电池养护模式（标准充满 / 均衡养护 / 长寿命保护）
  - 关机 USB 对外充电、通电/开盖自动开机、关机查看电量保持天数
  - Win 键 / Fn 键硬件锁
- **原生体验与纯 Rust 集成**
  - 无边框窗口与自绘右上角控制按钮、浅色/深色/跟随系统自动切换、轻量跨平台系统托盘（`cpui-desktop`）
  - 单实例限制（重复启动自动唤醒已有主窗口）、关闭最小化至托盘并自动暂停遥测（`--tray`）
  - 原生事件驱动监听（蓝牙 / 触摸板 / 摄像头 / 电源状态 / 休眠唤醒），零轮询同步状态
  - Linux 端注册标准 `platform_profile`（对接 GNOME / KDE 电源滑块）、`hwmon`（对接 `lm-sensors`）、WMI 硬件热键与非 root `udev` 规则

---

## 代码目录

```text
├── crates/               # 纯 Rust 硬件协议、Windows/Linux 后端、CLI 与 CPUI 图形界面
│   ├── proto/            # BYD ACPI WMI / 风扇表 / USB 键盘协议编解码
│   ├── core/             # 硬件领域模型与跨平台 Backend Trait
│   ├── backend-windows/  # Windows WMI / EC 邮箱 / HID / NVML 后端
│   ├── backend-linux/    # Linux sysfs / hidraw / NVML 后端
│   ├── cli/              # 轻量命令行工具（xptera-cli）
│   └── ui-cpui/          # 纯 Rust CPUI 一体化桌面端（x-ptera，含 sysctrl / syswatch / 托盘）
├── kernel/xptera-wmi/    # Linux DKMS 内核驱动（platform_profile / hwmon / sysfs）
├── packaging/            # Windows / Linux 桌面与 udev 打包资源
└── debian/               # Debian / Ubuntu 标准 .deb 打包配置
```

---

## 支持范围

- **机型**：机械革命 翼龙 16X 全系配置（运行时自动读取 CPU/GPU 型号、风扇上限、功耗墙与风扇曲线）
- **Windows**：Windows 10 / 11 (x64)
- **Linux**：Ubuntu 26.04（Linux 7.0+）及其他 Linux 6.14+ 发行版 (x86_64)

> [!NOTE]
> **真机验证情况**（界面、功能与跨平台细节仍在持续迭代完善中）：
> - **Windows**：核心硬件控制、纯 Rust CPUI 一体化界面、无边框窗口、事件驱动系统托盘与外设开关已完成真机实测。
> - **Linux**：`xptera-wmi` DKMS 内核驱动、Rust 后端与非 root `udev` 规则已完成 Ubuntu 26.04（Linux 7.0）实机验证；纯 Rust CPUI 桌面端与新版 `.deb` 打包配置待进一步实测。

---

## 构建与打包

### Windows（纯 Rust 单文件构建）

依赖 Rust 工具链（MSVC）：

```powershell
# 编译纯 Rust 一体化控制中心（target\release\x-ptera.exe，约 5.3 MB，零外部 DLL）
cargo build --release -p xptera-ui-cpui

# 如需 CLI 工具
cargo build --release -p xptera-cli
```

### Ubuntu / Debian（标准 `.deb` 打包）

依赖 `debhelper`、`dh-sequence-dkms`、`cargo`、`rustc`：

```bash
sudo apt build-dep .
dpkg-buildpackage -us -uc -b
sudo apt install ../x-ptera_*.deb
```

> 单一 `.deb` 包已内置 `xptera_wmi` DKMS 内核驱动与 `udev` 权限规则。若系统开启了 Secure Boot，安装过程中会自动拉起 MOK 密钥注册引导，按提示设置一次性密码并重启完成 `Enroll MOK` 即可永久生效；未开启 Secure Boot 时安装完成会自动加载驱动，无需重启。

安装完成后即可从应用菜单启动 **X-Ptera**，或在终端直接运行 `XPtera` / `xptera-cli`。

---

## 命令行工具（`xptera-cli`）

```bash
xptera-cli status                        # 查看完整硬件状态
xptera-cli telemetry                     # 查看温度、风扇、独显实时遥测
xptera-cli set-mode performance          # 切换性能模式 (quiet/balanced/performance/custom)
xptera-cli set-quick-cool on             # 开启/关闭一键强冷
xptera-cli set-battery long-life         # 切换电池养护模式 (standard/balanced/long-life)
xptera-cli set-light on --brightness 75 --effect steady --color "#2979FF"
```

---

## 开源许可

- 主项目代码（Rust 与 Qt 6 GUI）：[GPL-3.0-or-later](LICENSE)
- Linux 内核模块（`kernel/xptera-wmi/`）：`GPL-2.0-or-later`
- 第三方组件声明详见 [NOTICE.md](NOTICE.md)
