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
| `0ce4c4e` | TB710FU: document release 66 customizations and rebuild workflow |
| `5c60751` | identity: allow an identity override file for cells |
| `7239331` | TB710FU: replay Xiaomi Pad 8 Pro cell identity as configuration |
| `8c19bab` | droidloom-wayland: keep direct layers without wp_alpha_modifier_v1 |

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

### 机型身份（Xiaomi Pad 8 Pro）

记录见 `D:\TB710FU-droidloom\Droidloom-机型身份修改记录.md`。分支在 `5c60751` 中加入
`/etc/droidloom/identity.conf` 覆盖能力，配置模板为
`tb710fu/identity/xiaomi-pad-8-pro.conf`，目标 `getprop` 与记录一致：

| 属性 | 值 |
|---|---|
| `ro.product.brand` / `ro.product.manufacturer` | `Xiaomi` |
| `ro.product.model` | `25091RP04C` |
| `ro.product.device` / `ro.product.name` | `piano` |
| `ro.product.board` | `sun` |
| `ro.product.marketname` | `Xiaomi Pad 8 Pro` |
| `ro.build.characteristics` | `tablet` |
| `ro.build.version.release` / `sdk` / `security_patch` | `17` / `37` / `2026-06-05` |
| `ro.build.fingerprint` | `Xiaomi/piano/piano:17/CP2A.260605.016/15885347:user/release-keys` |

原记录在较早的 supervisor 上通过改 `product.img`、systemd drop-in 绑定伪设备树文件以及
`LD_PRELOAD` 垫片实现；`v0.1.0-66` 已含 `acf3f62`（在所有分区 `build.prop` 投影主机
身份并归一化指纹），会覆盖镜像中的 `ro.product.device`/`name` 与指纹，所以旧做法在 66 上
不能得到记录值。本分支不改 `product.img`、不安装 LD_PRELOAD 垫片与包装脚本：
`identity.rs` 读取 `/etc/droidloom/identity.conf` 覆盖 `model`/`manufacturer`/
`device`/`name`/`chassis`，并用 `property.*` 附加 `ro.product.board`、
`ro.product.marketname`、`ro.build.characteristics`；构建版本字段保持 release 66 原生
值（Android 17 / `CP2A.260605.016` / `15885347`），指纹与 `ro.build.flavor`/
`description`/`display.id` 由 `app_properties.rs` 按 `Xiaomi/piano/piano` 与
`piano-user` 归一化。没有该配置文件时仍完全按主机设备树与 hostname 推导。

构建并安装（平板）：

```bash
# 仓库根目录；产物为 target/release/droidloom-supervisor
cargo build --locked --release -p droidloom-supervisor --bin droidloom-supervisor
# 备份当前 supervisor 以便回滚
cp -a /usr/bin/droidloom-supervisor /usr/bin/droidloom-supervisor.before-identity
install -m0755 target/release/droidloom-supervisor /usr/bin/droidloom-supervisor
install -d -m0755 /etc/droidloom
install -m0644 tb710fu/identity/xiaomi-pad-8-pro.conf /etc/droidloom/identity.conf
```

新存储：Keystore 的 key blob 与创建存储时的构建身份/指纹绑定，修改指纹后旧存储会报
`INVALID_KEY_BLOB`、user 0 停在 `RUNNING_LOCKED`；旧存储保留不动，按记录新建目录并切换
`data_dir`（父目录 root:root 0700，`data`/`metadata` 0755）：

```bash
NEW=/var/lib/droidloom/users/1000/host-storage-YYYYMMDD
install -d -o root -g root -m0700 "$NEW"
install -d -o root -g root -m0755 "$NEW/data" "$NEW/metadata"
python3 -I - "$NEW" /etc/droidloom/cell.json [ /etc/droidloom/cell-oem.json ] <<'PY'
import json, sys
new = sys.argv[1]
for path in sys.argv[2:]:
    with open(path) as f:
        spec = json.load(f)
    spec["data_dir"] = new
    with open(path, "w") as f:
        json.dump(spec, f, indent=2)
PY
```

然后重启：先停用户级 `droidloom.service` 与 `droidloomd.service`，装好配置后
`systemctl start droidloomd.service`，再启动用户级 `droidloom.service`，用记录中的
`nsenter -t "$(pgrep -f '^zygote64$' | head -1)" -m -u -i -p -- getprop` 核对上表。
若平板仍留有原记录的 `/etc/systemd/system/droidloomd.service.d/60-tb710fu-dt-model.conf`、
`/usr/local/libexec/tb710fu-droidloom-dtmodel/run`、`/usr/local/lib/tb710fu-dtmodel.so`、
`/usr/bin/droidloom-supervisor.real-tb710fu`，可删除或还原，本配置不再需要它们。

回滚：删除 `/etc/droidloom/identity.conf`，用
`/usr/bin/droidloom-supervisor.before-identity`（或发行版包）恢复
`/usr/bin/droidloom-supervisor`，把 `cell.json`（及存在的 `cell-oem.json`）的
`data_dir` 指回原存储（例如 `host-storage-20261214-66`），再重启服务。
`ro.build.characteristics=tablet` 不会带来左右分栏；平行视界是系统级功能，Droidloom
未提供。原记录中的输入法合成问题不属于机型身份改动。

## 已验证（2026-12-15）

- 身份覆盖：按上述流程构建并安装 `droidloom-supervisor`、`/etc/droidloom/identity.conf`
  （`b23bfb26325fcfdbb4fa95f8afbcb447b03726bfdc3ca36461687258ec1f0559`），新建
  `host-storage-20261215` 并把 `cell.json` 的 `data_dir` 指向它（旧
  `host-storage-20261214-66` 保留）。重启后 Android `getprop`：`ro.product.brand`/
  `ro.product.manufacturer`=`Xiaomi`、`ro.product.model`=`25091RP04C`、
  `ro.product.device`/`ro.product.name`=`piano`、`ro.product.board`=`sun`、
  `ro.product.marketname`=`Xiaomi Pad 8 Pro`、`ro.build.characteristics`=`tablet`、
  `ro.build.fingerprint`=`Xiaomi/piano/piano:17/CP2A.260605.016/15885347:user/release-keys`；
  user 0 为 `RUNNING_UNLOCKED`，无 `INVALID_KEY_BLOB`。
- 直接图层：`com.newskyer.draw` PadActivity 笔迹期间 `Droidloom frame lane 4 for layer 75`
  生效；开启 trace 后宿主统计 `lane_frame_presented=41`、`lane_frame_discarded=3`，
  Android `timing_sf_fallback_render` 仅 7 次且全在绘制前（1097.8–1104.3s，绘制在
  1108.1/1110.2s 起）。书架页仍因 `an edge off the host's pixel grid` 回退合成。
  transform=3（mutter 73c65007 已部署）：`Page flip failed=0`、内核
  `invalid damage clip=0`，旋转后重新授予 lane 5（`from frame 1003`），第二笔
  `lane_frame_presented=22`、`lane_frame_discarded=1`、无回退渲染；transform 已恢复 0。
- mutter 与系统升级共存：对 `/usr/lib/aarch64-linux-gnu/libmutter-18.so.0.0.0` 添加本地
  diversion 到 `/usr/lib/aarch64-linux-gnu/mutter-18/libmutter-18.so.0.0.0.distrib`
  （`dpkg-divert --local --no-rename --divert ... --add ...`）；mutter 包已升级到
  `50.1-0ubuntu2.6`，同版本重装验证官方库只写入 `.distrib`，真实路径仍是补丁库
  （SHA-256 `e7a2e56489261bca7a99d6f058ca732c9c44de18d7bb9cd0f09a078ff740e408`），
  `libmutter-18.so.0` 仍指向 `.so.0.0.0`，`ldconfig -p` 解析到补丁库；
  `ldconfig` 不扫描 `mutter-18/`，避免同目录 `.distrib` 被选为 SONAME 目标。

## 归档产物

早期产物归档在 `D:\TB710FU-droidloom\tb-android-stylus-backup-2026-12-15\`；2026-12-15
重新构建的宿主、supervisor、mutter 补丁库与身份配置在
`D:\TB710FU-droidloom\tb-system-image-artifacts-2026-12-15\`（见其 `README.md`）。
上一段所述 `libinputflinger.so` 与 `presenter/droidloom-wayland-66-stylus` 位于旧归档：

- `libinputflinger.so`：SHA-256 `828c46426d8e85137ae4507ddc1b7d02cd90a58e45c90b0ad4cb686059794242`，
  平板部署路径 `/usr/lib/droidloom/runtime/lib64/libinputflinger.so`。
- `presenter/droidloom-wayland-66-stylus`：SHA-256 `475c6d4254d850f752e8660f60bcf85bb206ada8c30af27be21724f3561b8f9b`，
  平板部署路径 `/usr/bin/droidloom-wayland`。
- `patches/`：本分支相对 `fbf986d` 的 format-patch 补丁系列。
- 原版 66 备份在平板 `/root/droidloom-66-backup/`：
  `libinputflinger.stock-66`（`c01c0ad92b56dd45dcb9998274e91811f8bca1208b8b02c374a0ba0526dac800`）、
  `droidloom-wayland.stock-66`（`58b71622a7796f41f0bab86798708df1784292a13075bbe4fb948da3a06334c6`）。

## 重新构建

### 宿主端 droidloom-wayland 与 droidloom-supervisor（WSL 交叉编译，勿在平板编译）

在 WSL（Ubuntu 26.04 x86_64）交叉构建 aarch64 产物。WSL 需有 rustup 工具链 1.93.0
（`minimal` + `clippy`/`rustfmt`，目标 `aarch64-unknown-linux-gnu`）、
`aarch64-linux-gnu-gcc` 15，以及带 pkg-config 文件的 arm64 sysroot（本次用
`/root/mutter-sysroot`，由 `dpkg-deb -x` 解包的 arm64 deb 组成）。可复用脚本：
`D:\TB710FU-droidloom\tb-system-image-artifacts-2026-12-15\build\{setup-rust.sh,build-droidloom.sh}`。

```bash
export PATH=/root/.cargo/bin:$PATH
SYSROOT=/root/mutter-sysroot
rm -rf /root/dl-src && mkdir -p /root/dl-src
cp -a /mnt/d/TB710FU-fixes/TB710FU-droidloom-src/. /root/dl-src/
rm -rf /root/dl-src/.git /root/dl-src/target
cd /root/dl-src
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
export PKG_CONFIG_SYSROOT_DIR=$SYSROOT
export PKG_CONFIG_LIBDIR=$SYSROOT/usr/lib/aarch64-linux-gnu/pkgconfig:$SYSROOT/usr/share/pkgconfig
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=--sysroot=$SYSROOT"
cargo build --locked --release --target aarch64-unknown-linux-gnu \
  -p droidloom-wayland --bin droidloom-wayland \
  -p droidloom-supervisor --bin droidloom-supervisor -j 4
install -m0755 target/aarch64-unknown-linux-gnu/release/droidloom-wayland /usr/bin/droidloom-wayland
install -m0755 target/aarch64-unknown-linux-gnu/release/droidloom-supervisor /usr/bin/droidloom-supervisor
```

2026-12-15 用该流程以 `7239331` 加工作区直接图层修改（随后提交为 `8c19bab`）构建：
`droidloom-wayland` SHA-256
`8918bcd9f6ab31b9d3af9a64bfd376bca0b2243972860691f0bb306275312d82`（含本分支标题栏/
手写笔与下方“无 alpha modifier 的直接图层”修改），`droidloom-supervisor` SHA-256
`aeebbe0b9e18e299c4c22790385f3870f212e6e3d5006e620ada350a997e0eff`（含机型身份覆盖）。
旧产物归档：`D:\TB710FU-droidloom\tb-system-image-artifacts-2026-12-15\droidloom\`。

### 无 alpha modifier 的直接图层（2026-12-15，提交 `8c19bab`）

mutter 50.1 未实现 `wp_alpha_modifier_v1`。此前 `graphics/droidloom-wayland/src/layers.rs`
在宿主绑不到该全局对象时把每个任务的 `layer_config()` 降级为仅 `CONFIG_EVENTS`，
SurfaceFlinger 于是对全部任务走合成回退（`composes: no configuration`）。
现改为：`layer_config()` 只要任务可呈现且未挂起就声明支持直接图层；`View.alpha` 变为
`Option`，只有合成器提供 alpha modifier 时才创建；场景中若存在 `alpha != u32::MAX` 的层
而宿主没有 alpha modifier，仅该场景以 `SCENE_RETRY`（-11）拒绝，下一帧可重试。
全不透明层（常见应用场景、画布笔迹）因此在 GNOME 下可走直接图层/帧通道（`frame lane`）；
但 GNOME 没有 `denial-exact-placement-v1`，层边不在逻辑像素网格上时仍回退
（logcat `composes: an edge off the host's pixel grid` / `moving after composition`）。
补丁见归档 `droidloom/patches/0011-*.patch` 与 `docs/architecture.md` 同步说明。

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
5. 身份覆盖：cherry-pick `5c60751`，保留 `/etc/droidloom/identity.conf`，并在每次
   `pacman` 升级后重新安装本分支构建的 `/usr/bin/droidloom-supervisor`（发行版包会覆盖它）。

## 已知限制

- Android 侧在屏幕旋转（含 270°/transform=3）、半屏、窗口模式下的笔坐标映射已修复并实测正常
  （用户 2026-12-15 复测确认；2026-12-15 也在 mutter 73c65007 + 直接图层补丁下复测了
  transform=3 绘制）。
- 手写笔振动（haptic）由 `D:\TB710FU-droidloom\pen-toolkit` 独立处理，不在本仓库。
