# X-Ptera

> [!WARNING]
> **项目仍在积极开发中（Work in Progress）**：当前尚未发布正式 Release 版本，界面、功能与跨平台细节仍在持续迭代完善中。
> - **Windows**：核心硬件控制、Qt 6 MD3 界面、跨平台轻量托盘、极简状态浮窗与 WiX 5 `.msi` 安装包已完成真机实测。
> - **Linux**：Ubuntu 26.04（Linux 7.0）已完成 DKMS 内核驱动、Rust 后端、Qt 6 界面、非 root `udev` 权限及 `.deb` 打包安装全流程真机实测验证。

**X-Ptera** 是面向 **机械革命 · 翼龙 16X（Mechrevo YiLong 16X）** 系列笔记本的开源跨平台硬件控制中心，支持 **Windows** 与 **Linux**。

基于 **Rust 原生动态库（`xptera_ffi`）** + **Qt 6 Material Design 3** 构建，强调极低资源占用（Windows 托盘后台物理内存 < 2 MB、前台待机 CPU < 1%）与清爽流畅的 Material You 交互体验；在 Linux 端通过 DKMS 内核驱动原生融入系统电源档位与传感器生态。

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
- **原生体验与极简浮窗**
  - 无边框圆角窗口、Material You 多彩主题与深浅色持久化、跨平台轻量系统托盘（无 `Qt6Widgets` 依赖）
  - 单实例限制（重复启动自动唤醒已有主窗口）、关闭最小化至托盘与开机后台自启动（`--tray`）
  - 可开关的极简类官方状态浮窗（性能模式 / 一键强冷 / 跨平台 `NumLock` 开关；关闭开关后彻底停止后台监听与轮询）
  - Linux 端注册标准 `platform_profile`（对接 GNOME / KDE 电源滑块）、`hwmon`（对接 `lm-sensors`）、WMI 硬件热键与非 root `udev` 规则

---

## 代码目录

```text
├── crates/               # Rust 硬件协议、Windows/Linux 后端、CLI 与原生 FFI 动态库
│   ├── proto/            # BYD ACPI WMI / 风扇表 / USB 键盘协议编解码
│   ├── core/             # 硬件领域模型与跨平台 Backend Trait
│   ├── backend-windows/  # Windows WMI / EC 邮箱 / HID / NVML 后端
│   ├── backend-linux/    # Linux sysfs / hidraw / NVML 后端
│   ├── ffi/              # 原生 C-ABI 动态库（xptera_ffi + 跨平台托盘 + NumLock 监听）
│   └── cli/              # 轻量命令行工具（xptera-cli）
├── gui/                  # Qt 6 / QML Material Design 3 图形界面（XPtera）
├── kernel/xptera-wmi/    # Linux DKMS 内核驱动（platform_profile / hwmon / sysfs）
├── packaging/            # Windows WiX 5 MSI 与 Linux 桌面/udev 打包资源
└── debian/               # Debian / Ubuntu 标准 .deb 打包配置
```

---

## 支持范围

- **机型**：机械革命 翼龙 16X 全系配置（运行时自动读取 CPU/GPU 型号、风扇上限、功耗墙与风扇曲线）
- **Windows**：Windows 10 / 11 (x64)
- **Linux**：Ubuntu 26.04（Linux 7.0+）及其他 Linux 6.14+ 发行版 (x86_64)

---

## 构建与打包

### Windows（源码构建与标准 `.msi` 打包）

依赖 Rust 工具链（MSVC）、CMake、Ninja、Qt 6.8+（MSVC 64-bit）、WiX Toolset v5：

```powershell
# 1. 编译 Rust 原生动态库与 CLI
cargo build --release -p xptera-ffi -p xptera-cli

# 2. 编译 Qt 6 GUI（XPtera.exe）
cmake -S gui -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="D:\Qt\6.8.3\msvc2022_64"
cmake --build build --parallel

# 3. 使用标准 CPack + WiX 打包中文 MSI（约 13.8 MB）
cpack --config build\CPackConfig.cmake -G WIX -B dist
```

### Ubuntu / Debian（标准 `.deb` 打包）

依赖 `debhelper`、`dh-sequence-dkms`、`cmake`、`ninja-build`、`cargo`、`rustc`、`qt6-base-dev`、`qt6-declarative-dev`：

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
