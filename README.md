# sspin

Windows 托盘截图与贴图工具。用 `cargo build --release` 构建，产物为 `target/release/sspin.exe`。

## 使用

从托盘菜单选择 Take Screenshot，或勾选 Enable Hotkey 后按 Alt+A。按住左键框选，松开后创建贴图，Esc 取消截图。

| 贴图操作 | 功能 |
| --- | --- |
| 滚轮 | 以窗口中心缩放，范围 0.01～256 倍 |
| 中键拖动 | 平移图像，缩放和拖动时连续填充像素 |
| V 移动工具 | 左键拖动窗口，双击恢复原尺寸并居中 |
| 右键 | 切换置顶 |
| R / A | 选择矩形或箭头，左键拖动。再次按 R 退出矩形工具 |
| T | 单击定位，输入或 Ctrl+V 粘贴单行文字，Enter 确认 |
| Tab | 显示或隐藏当前贴图的独立工具栏。悬停按钮时标题栏提示功能 |
| 工具栏色块 | 从左到右为白、黑、红、绿，默认红色，用于之后的标注 |
| Ctrl+Z / Ctrl+Y | 撤销 / 重做。工具栏清空也可撤销 |
| S / Ctrl+C | 复制已确认的原尺寸合成图，编辑文字时请先按 Enter |
| Esc | 取消草稿，没有草稿时关闭当前贴图 |

## Lab 局部分析与标注

框选一张贴图，复制下面的 JSON，点一下贴图并按 Ctrl+V。红圈出现在左上，紫色箭头指向红圈，文字在下方。Ctrl+Z 撤销整批。编辑文字期间 Ctrl+V 仍然粘贴文字。请用至少 200 × 120 的贴图试用。

```json
{
  "size": [400, 240],
  "actions": [
    {"name":"draw","shape":"circle","points":[[35,30],[145,110]],"color":"red"},
    {"name":"draw","shape":"arrow","points":[[265,145],[148,73]]},
    {"name":"label","x":40,"y":150,"text":"检查这里","color":"blue"}
  ]
}
```

这是 SSPIN 的本地标注协议，支持 SayHand 的部分绘图语义。可用形状为 box、circle、line 和 arrow，每个形状取两个端点。坐标从零开始，包含末端像素。size 表示模型输入图的宽高，省略时使用实际区域尺寸。最多 128 KiB、128 条标注，格式或坐标有误时整批拒绝。仅手动粘贴时读取剪贴板。

在 `run_with` 的工作线程中实现 `sspin::lab::Vision`，调用 `client.analyze(id, Some(rect), prompt, &model)`。模型只收到选中的原图区域，返回上述 JSON。使用 None 分析整张原图。结果按原贴图 ID 提交，关闭贴图后提交失败。当前未内置云服务或语音识别。

`sspin::lab::displays()` 枚举屏幕，`capture_display(id)` 按需采集指定屏幕。用 `desktop_point` 转换虚拟桌面坐标，`changed_since` 比较前后两次采集。托盘截图和 Alt+A 仍使用主屏。

## 在 Rust 中调用标注功能

从托盘退出已有实例，运行 `cargo run --example annotate`。示例会创建一张白底贴图，并在同一批操作中添加蓝色矩形、红色箭头和中文文字。可以继续用工具栏编辑，按 Ctrl+Z 一次撤销整批。完整代码见 [examples/annotate.rs](examples/annotate.rs)。

主线程调用 `sspin::run_with`，回调在工作线程运行，参数是可克隆的 `sspin::annotations::AnnotationClient`。这是进程内接口。没有启动网络服务，示例也不会向模型发送任何图片。调用会等待事件循环响应，异步运行时中应放在阻塞工作线程。

| 方法 | 作用 |
| --- | --- |
| `open(frame, (x,y))` | 按桌面坐标创建贴图，返回 PreviewId。像素数据用 Frame::from_rgba 构造 |
| `list()` | 列出手动截图和程序创建的窗口，含 ID、标题、原图宽高、有效标注 |
| `edit(id, Edit::Add(marks))` | 提交 1～128 条指令，整批验证后写入并请求重绘 |
| `edit(id, Edit::Undo / Redo / Clear)` | 对指定窗口的共享历史执行撤销、重做或清空 |
| `snapshot(id, Layer::Original)` | 读取无标注原图 |
| `snapshot(id, Layer::Annotated)` | 读取含标注的原尺寸画面，用 Frame::to_rgba 获取字节 |

坐标从原图左上角 (0,0) 起算，与窗口位置和当前缩放无关。颜色用 0xRRGGBB。矩形不含右边界和下边界，箭头起终点必须在图内。文字以左上角定位，单行最多 256 个字符，超出原图的部分会裁掉。模型分析缩小过的图像时，调用前应先将坐标映射回原图。窗口 ID 仅在本次进程中有效，关闭后访问会返回错误。

`screen-core::Document` 负责独立于窗口的原图、历史和合成缓存，文字由平台提供灰度蒙版。新增和重做只绘制新增的一批，撤销时从最近的清空点重新合成。工具栏、草稿和窗口缩放不进入导出图像。

## 工程结构

- `sspin` 管理托盘、全局热键、后台按需截图和 winit 窗口。
- `crates/screen-core` 提供像素格式转换、裁剪、标注和视口渲染，不依赖 Windows 窗口或截图设备。
- `cargo test -p screen-core` 运行图像测试，`cargo test --workspace` 验证整个工作区。

## 平台和渲染后端

桌面应用当前仅支持 Windows。Cargo 根据目标平台选择依赖和实现，通常无需手动指定系统。以下命令用于 Windows 开发机。

| 命令 | 用途 |
| --- | --- |
| `cargo build --release` | 默认启用 Direct2D 框选，初始化或绘制失败时自动切换 softbuffer |
| `cargo build --release --no-default-features` | 禁用 sspin 的 Direct2D 框选，强制软件渲染 |
| `cargo build --release --target x86_64-pc-windows-msvc` | 明确指定 64 位 Windows MSVC 目标 |
| `cargo test -p sspin hidden_overlay -- --ignored` | 用合成图像和隐藏窗口验证原生绘制与设备丢失回退 |
| `cargo test -p sspin --no-default-features hidden_overlay -- --ignored` | 验证纯软件路径 |

普通 Release 构建写入 `target/release/sspin.exe`。显式指定目标时，输出目录为 `target/<target>/release/`。

### 如何接入其他平台

1. 在 `src/platform/` 中增加系统实现，由 `src/platform/mod.rs` 按目标选择。分别提供单实例、主屏捕获、预览窗口属性、工具窗口与显示器工作区、文字光栅化和选区渲染器。优先返回 `Ok(None)` 复用软件渲染，通过 `NativeOverlay` 接入原生绘制。
2. 在 `Cargo.toml` 按目标配置依赖，并在 `src/main.rs` 和 `src/lib.rs` 启用新系统的桌面入口。分别验证托盘、全局快捷键、剪贴板、截图权限、全屏与 DPI。切换编译目标本身无法补齐系统功能。
3. 保持 `screen-core` 无系统依赖。冻结帧使用物理像素，矩形坐标为左闭右开、上闭下开。所有后端使用相同的遮罩区域和边框定义，裁剪从原始帧读取。

Direct2D 每次框选上传一张原图，在原图上绘制选区外的半透明遮罩与白色内边框。软件路径通过 softbuffer 的缓冲年龄判断上一帧是否可复用，复用时只改写变化区域，再提交窗口缓冲区。贴图预览继续使用独立的 CPU 缩放渲染。

每张贴图有独立的半透明工具窗口，默认在下方居中，底部空间不足时改放在上方。上下均放不下时移到贴图底部，可按 Tab 隐藏。小图宽度无需容纳整条工具栏。Windows 通过所属窗口和 UpdateLayeredWindow 显示工具栏，移动时仅同步位置，切换工具或色块时独立提交位图。整条工具栏共用浅灰色半透明底板，选中项加深。按钮间隙不触发操作，也不会把点击传给下方窗口。

# 依赖

- winit 窗口管理器
- tray-icon 任务栏小图标
- xcap 屏幕像素缓存捕获
- windows windows接口
- softbuffer 渲染库
- image 图像处理库
- rdev 热键监听库

# 事项

- [x] 热键监听线程
- [x] 创建全屏窗口
- [x] Alt+A获取当前主屏幕的图像内容并创建全屏窗口
- [x] 保留原始帧并绘制选区外的半透明遮罩
- [x] 全屏窗口渲染暗化图像内容
- [x] 鼠标左键框选内容，使用正常图像替换框选中的暗化内容
- [x] 截取框选内容的正常缓存
- [x] 创建预览窗口
- [x] 渲染框选内容到预览窗口
- [x] 预览窗口-保存内容
- [x] 预览窗口-鼠标右键单击固定窗口到顶置
- [x] 预览窗口-鼠标滚轮缩放内容
- [x] 预览窗口-鼠标左键双击恢复正常缩放大小
- [x] 预览窗口-窗口大小改变渲染逻辑
- [x] 预览窗口-剪切板贴贴图像数据
- [x] 创建任务栏小图标
- [x] 小图标右键菜单
- [x] 小图标右键菜单-切换热键监听功能实现
- [x] 小图标右键菜单-截图功能实现
- [x] 小图标右键菜单-退出功能实现
- [x] 修复预览窗口缩放后渲染不正确的问题（使用窗口尺寸而非图像尺寸）
- [x] 优化预览窗口鼠标操作：左键拖动窗口、中键拖动图像、右键置顶
- [x] 预览窗口-视口裁剪优化：只渲染可见像素区域，提升大窗口渲染性能
- [x] 预览窗口-绘制模式（R键切换）：在图像上绘制红色矩形边框
- [x] 预览窗口-绘制模式边界检查：矩形超出图像范围时跳过写入并提示
- [x] 预览窗口-工具栏和标题栏显示当前工具
- [x] 预览窗口-标题栏显示置顶状态：[PIN]置顶后缀
- [x] 预览窗口-绘制模式下支持中键拖动图像视图

# 待办

- [ ] （暂无）
