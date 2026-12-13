# 翼龙 16X 控制中心（YiLong 16X Control Center）

> [!WARNING]
> **项目仍在积极开发中（Work in Progress）**：当前尚未发布正式 Release 版本，界面、功能与打包方式仍在持续迭代完善中。
> - **Windows**：核心功能与 Qt 6 界面已完成真机实测，`.msi` 打包配置待进一步完善。
> - **Linux**：Ubuntu 26.04（Linux 7.0）已完成 DKMS 内核驱动、Rust 后端、Qt 6 界面、非 root `udev` 权限及 `.deb` 打包安装全流程真机实测验证。

面向 **机械革命 · 翼龙 16X** 系列笔记本的开源跨平台硬件控制中心，支持 **Windows** 与 **Linux**。

基于 **Rust 原生动态库**（零子进程开销）+ **Qt 6 Material Design 3** 界面构建，兼顾极低资源占用（300 Hz 屏前台稳态待机 CPU < 1%，最小化自动暂停轮询）与现代化多彩 Material You 视觉体验；在 Linux 端通过 DKMS 内核模块原生融入桌面电源模式与传感器生态。

---

## 核心功能

- **性能调度与散热**
  - 四档性能模式切换（静音 / 均衡 / 狂暴 / 自定义），自动遵循插拔电安全策略
  - 一键强冷（风扇全速散热）
  - 交互式 10 档 CPU / GPU 自定义风扇曲线编辑器与风扇响应灵敏度（默认 / 灵敏 / 平缓）
  - 自定义模式下调节 CPU 功耗墙（`SPL` / `sPPT` / `fPPT`）与 `TjMax` 温度墙，自动联动防越界
- **实时监控**
  - CPU / GPU 温度、双风扇转速、实时温度曲线、电池状态监控
  - NVIDIA 独显实时功耗、动态 TGP 上限、核心/显存频率与占用率（混合模式下自动检测独显状态，不唤醒休眠独显）
- **键盘 RGB 灯效**
  - 完整适配翼龙 16X 单区 RGB 键盘（`常亮 / 呼吸 / 渐变 / 渐变呼吸`）
  - 亮度调节、预设调色板与自定义 RGB、一键跟随/同步界面主题色
  - 6 档空闲自动熄灭定时（永不 / 20 秒 / 1 分钟 / 30 分钟 / 1 小时 / 3 小时），配置直接固化至键盘硬件 Flash
- **设备与电源管理**
  - 硬件显卡输出模式切换（混合输出 / 独显直连 / 仅核显）
  - 电池养护模式（标准充满 / 均衡养护 / 长寿命保护）
  - 关机 USB 对外充电、通电/开盖自动开机、关机查看电量保持天数
  - Win 键 / Fn 键硬件锁
- **现代体验与 Linux 原生融合**
  - 无边框圆角窗口、多套 Material You 主题色与深浅色模式自动持久化、系统托盘快捷切换
  - Linux 端注册标准 `platform_profile`（对接 GNOME / KDE 电源滑块）、`hwmon`（对接 `lm-sensors`）、硬件快捷键事件与非 root `udev` 权限规则

---

## 支持范围

- **机型**：机械革命 翼龙 16X 全系配置（运行时自动读取 CPU/GPU 型号、风扇上限、当前功耗墙与风扇曲线，无单一配置硬编码）
- **Windows**：Windows 10 / 11 (x64)
- **Linux**：Ubuntu 26.04（Linux 7.0+）及其他 Linux 6.14+ 发行版 (x86_64)

---

## 构建与打包

### Ubuntu / Debian（标准 `.deb` 打包）

依赖 `debhelper`、`dh-sequence-dkms`、`cmake`、`ninja-build`、`cargo`、`rustc`、`qt6-base-dev`、`qt6-declarative-dev`：

```bash
sudo apt build-dep .
dpkg-buildpackage -us -uc -b
sudo apt install ../yl16x-wmi-dkms_*.deb ../yilong16x-control-center_*.deb
```

> 若系统开启了 Secure Boot，DKMS 安装内核模块后会提示完成 MOK 密钥导入并重启一次即可生效；未开启 Secure Boot 时首次安装后可执行 `sudo modprobe yl16x_wmi` 或重启一次即可立即启用（后续开机自动加载）。

安装完成后即可从应用菜单启动 **翼龙 16X 控制中心**，或在终端直接运行 `YiLong16XGui` / `yl16x`。

### Windows（源码构建与标准 `.msi` 打包）

依赖 Rust 工具链（MSVC）、CMake、Ninja、Qt 6.8+（MSVC 64-bit）：

```powershell
# 1. 编译 Rust 原生动态库与 CLI
cargo build --release -p yl16x-ffi -p yl16x-cli

# 2. 编译 Qt 6 GUI
cmake -S gui-qt -B build-qt -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="D:\Qt\6.8.3\msvc2022_64"
cmake --build build-qt --parallel

# 3. 使用标准 CPack + WiX v4/v5 打包 MSI（需先安装 WiX Toolset）
cpack --config build-qt\CPackConfig.cmake -G WIX -B dist
```

---

## 命令行工具（`yl16x`）

除图形界面外，内置轻量命令行工具 `yl16x`，适合脚本或自动化调用：

```bash
yl16x status                        # 查看完整硬件状态
yl16x telemetry                     # 查看温度、风扇、独显实时遥测
yl16x set-mode performance          # 切换性能模式 (quiet/balanced/performance/custom)
yl16x set-quick-cool on             # 开启/关闭一键强冷
yl16x set-battery long-life         # 切换电池养护模式 (standard/balanced/long-life)
yl16x set-gpu-mode discrete         # 切换显卡 MUX 模式 (hybrid/discrete/integrated，重启生效)
```

---

## 开源协议与免责声明

本项目基于 [GPL-3.0-or-later](LICENSE) 开源发布，第三方组件与社区致谢见 [NOTICE.md](NOTICE.md)。

本软件为非官方开源工具，涉及 EC 寄存器、风扇策略与功耗墙调节，请在理解参数含义的前提下使用。
