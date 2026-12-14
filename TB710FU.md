# TB710FU Droidloom source

Lenovo TB710FU（SM8650，Ubuntu 26.04 arm64，GNOME 50 Wayland）上使用的 Droidloom
定制源码。基于 Droidloom 0.1.0 release 66（tag `v0.1.0-66`，commit `fbf986d`）。

- 本仓库：`https://github.com/zz6zz666/TB710FU-droidloom-src`（fork 自 `denialwm/droidloom`）
- 上游 remote：`upstream` → `https://github.com/denialwm/droidloom.git`
- 定制分支：`tb710fu-66`（`main` 保持与上游一致）

## 提交

在 `v0.1.0-66`（`fbf986d`）之上的提交：

| 提交 | 内容 |
|---|---|
| `88a6118` | droidloom-wayland: hide the client title bar when maximized or portrait |
| `74454ba` | droidloom-wayland: drop decorations outright when hiding the title bar |
| `1a9a837` | droidloom-wayland: hide the title bar on full-height windows |
| `3351420` | droidloom-wayland: forward tablet pen contacts as pressure touch |
| `c3a6ba7` | droidloom: forward complete stylus state to Android |
| `d1299e0` | droidloom-input: receive 64-byte stylus records |
| `fa9d664` | droidloom-update: trim framework-build for ARM64 stylus rebuilds |

标题栏部分（88a6118–1a9a837）与 `D:\TB710FU-droidloom\tb-android-window-controls-backup-2026-12-14`
记录一致。手写笔部分（3351420–d1299e0）把 Linux Wayland `zwp_tablet_v2` 事件完整接到
Android 输入栈：

- 宿主端 `graphics/droidloom-wayland/src/stylus.rs`：proximity、tip、pressure、distance、
  tilt、rotation、按钮、橡皮；生成 64 字节 `KIND_STYLUS` 记录。
- Android 侧输入接收（编进 `libinputflinger.so` 的 in-process Rust）：
  `android/framework/droidloom-window-policy/src/{input.rs,input_ffi.rs}`、
  `jni/DroidloomInput.cpp`，按触点保留 stylus 状态并发送
  `ToolType::STYLUS`、`AINPUT_SOURCE_STYLUS`、`AXIS_PRESSURE`、
  `AXIS_DISTANCE`、`AXIS_TILT`、`AXIS_ORIENTATION`、hover 与按钮事件。
- 兼容标记：`DroidloomInput.cpp` 中的 `DROIDLOOM_STYLUS_WIRE=1;`，只有检测到该标记的
  新库，宿主端才发送 64 字节记录；原版 66 库仍退回普通触控（wire ABI 9）。
- Linux 侧前置条件（`/proc/support_pen=1` 的 `tb710fu-pen.service`、libinput
  `local-overrides.quirks` 分辨率）见 `D:\TB710FU-droidloom\TB710FU-手写笔-Linux修复记录.md`。

`fa9d664` 是 ARM64 增量重建 `libinputflinger.so` 所需的构建器改动：没有显式
`--native-bridge-source` 时不调用 `native_bridge::prepare_build`（避免访问稀疏树里
不存在的 `frameworks/libs/binary_translation`），并让默认 `framework-build` 只构建
`libinputflinger` 而不带 `services.jar`。

## 归档产物

对应的可部署文件与说明归档在
`D:\TB710FU-droidloom\tb-android-stylus-backup-2026-12-15\`：

- `libinputflinger.so`：SHA-256 `828c46426d8e85137ae4507ddc1b7d02cd90a58e45c90b0ad4cb686059794242`，
  平板部署路径 `/usr/lib/droidloom/runtime/lib64/libinputflinger.so`。
- `presenter/droidloom-wayland-66-stylus`：SHA-256 `475c6d4254d850f752e8660f60bcf85bb206ada8c30af27be21724f3561b8f9b`，
  平板部署路径 `/usr/bin/droidloom-wayland`。
- `patches/`：本分支相对 `fbf986d` 的 format-patch 补丁系列。
- 原版 66 备份在平板 `/root/droidloom-66-backup/`：
  `libinputflinger.stock-66`（`c01c0ad92b56dd45dcb9998274e91811f8bca1208b8b02c374a0ba0526dac800`）、
  `droidloom-wayland.stock-66`（`58b71622a7796f41f0bab86798708df1784292a13075bbe4fb948da3a06334c6`）。

## 重新构建

### 宿主端 droidloom-wayland

在工作树根目录（`vendor/` 为 `cargo vendor` 的依赖副本，约 213MB）：

```bash
cargo build --offline --locked --release -p droidloom-wayland -j 2
install -m0755 target/release/droidloom-wayland /usr/bin/droidloom-wayland
```

### Android 侧 libinputflinger.so（WSL Ubuntu builder 工作区）

本次构建工作区在 WSL Ubuntu 的 `/home/builder/droidloom-build`，AOSP 稀疏源码缓存
（228 个锁定项目，约 29GB）仍在 `/home/builder/droidloom-build/work/aosp-source`，
Soong 输出在 `/home/builder/droidloom-build/work/android-out`（约 8.2GB）。锁文件：
`android/manifest/m2-sparse-source-lock.json`（superproject `platform/superproject`
`refs/heads/android-17.0.0_r1`，commit `28f0bbddc24d56c8ec5a8df5342ac7a292184039`，remote
`https://android.googlesource.com/`）；基础镜像锁 `android/manifest/source-lock.json`
（`aosp` = `android-17.0.0_r1`，manifest commit
`5bc9a7ce1cd78dd53613bbfd0ebf506e1e4adb0f`；`aosp_ci_base` = Android 17 build
`15885347` / `CP2A.260605.016`）。`framework-build` 通过 projection journal 临时把
本仓库的 `android/inputflinger/*.patch`、`android/framework` 等投影进 AOSP 树，结束时
还原，所以 AOSP 缓存目录保持干净，无需修改 AOSP 源码或 fork AOSP。

把本分支同步到 builder 工作区副本并重建工具二进制后运行：

```bash
# 同步仓库（建议 rsync，排除 .git、target、vendor）
# wsl -u root: rsync -a --delete --exclude .git --exclude target --exclude vendor \
#   /mnt/d/TB710FU-fixes/TB710FU-droidloom-src/ /home/builder/droidloom-build/repo/
cd /home/builder/droidloom-build/repo
cargo build --locked --release -p droidloom-update
su - builder -c 'cd /home/builder/droidloom-build/repo && \
  /home/builder/droidloom-build/repo/target/release/droidloom-update --jobs 8 \
  framework-build --work /home/builder/droidloom-build/work --product droidloom_arm64'
```

产物：`/home/builder/droidloom-build/work/android-out/target/product/droidloom_arm64/system/lib64/libinputflinger.so`。
冷缓存首次约 15 分钟（7823 个目标）；缓存建立后只改 `input_ffi.rs` 的增量实测约 55 秒。
本次成功构建时 `droidloom-update` 二进制位于 `/home/builder/droidloom-build/cargo/release/droidloom-update`
（旧布局），命令相同。

注意：`fa9d664` 裁掉了 `services.jar`。若未来的 Droidloom 版本提升了配对 ABI
（services/InputFlinger/Composer 的 task-backend ABI 5、Services/InputFlinger/Composer
的 native input ABI 2、input wire ABI 9、host channels ABI 1），必须去掉该裁剪并按官方
`framework-build` 同时重建 `services.jar` 后配对部署。

## 部署与回滚

```bash
# 部署（备份见 /root/droidloom-66-backup/）
install -m0755 libinputflinger.so /usr/lib/droidloom/runtime/lib64/libinputflinger.so
install -m0755 droidloom-wayland-66-stylus /usr/bin/droidloom-wayland
runuser -u zz6zz666 -- env XDG_RUNTIME_DIR=/run/user/1000 \
  DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus \
  systemctl --user restart droidloom.service

# 回滚到 66 原版
install -m0755 /root/droidloom-66-backup/libinputflinger.stock-66 /usr/lib/droidloom/runtime/lib64/libinputflinger.so
install -m0755 /root/droidloom-66-backup/droidloom-wayland.stock-66 /usr/bin/droidloom-wayland
runuser -u zz6zz666 -- env XDG_RUNTIME_DIR=/run/user/1000 \
  DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus \
  systemctl --user restart droidloom.service
```

## 升级到新的 Droidloom 发布

1. 以新发布 tag 为基准备新分支，cherry-pick/rebase 上表提交。
2. 若 `android/manifest/source-lock.json` 或 `m2-sparse-source-lock.json` 未变，直接复用
   `/home/builder/droidloom-build/work/{aosp-source,android-out}` 缓存增量重建。
3. 若 AOSP 锁变化，按新锁重新 materialize/reconcile 稀疏源码后重建；保留
   `fetch_parallel.py`（`tools/`）的并行/重试思路，注意其中路径仍是旧的
   `/root/droidloom-build`，使用前改为当前工作区路径。
4. 重新生成并更新 `D:\TB710FU-droidloom\tb-android-stylus-backup-*` 归档与校验值。

## 已知限制

- Android 侧在屏幕旋转、半屏、窗口模式下曾反馈笔坐标映射错位；本分支截至 `tb710fu-66`
  未包含针对该问题的修复，使用时需实测确认。
- 手写笔振动（haptic）由 `D:\TB710FU-droidloom\pen-toolkit` 独立处理，不在本仓库。
