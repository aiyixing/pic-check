# Rust中的图片处理开源项目

## 1. image
- **功能**：Rust生态中最常用的图像处理库，支持多种格式和压缩算法
- **特点**：功能全面，适合日常使用，是Rust生态中处理图像的标准工具
- **链接**：[crates.io](https://crates.io/crates/image)

## 2. fast-image
- **功能**：高性能图像压缩库，支持PNG和JPEG格式的智能压缩
- **特点**：自动化构建多平台原生库，包括Windows x64和ARM64
- **链接**：[GitHub](https://github.com/lihongjie0209/fast-image)

## 3. mozjpeg
- **功能**：专门针对JPEG优化的库
- **特点**：压缩效果好
- **链接**：[crates.io](https://crates.io/crates/mozjpeg)

## 4. oxipng
- **功能**：PNG优化工具
- **特点**：无损压缩
- **链接**：[crates.io](https://crates.io/crates/oxipng)

## 5. webp
- **功能**：Google的WebP格式支持
- **链接**：[crates.io](https://crates.io/crates/webp)

## 6. truss-image
- **功能**：功能丰富的图像处理工具包
- **特点**：支持调整大小、裁剪、转换、优化、模糊、锐化和水印等操作，提供CLI、HTTP服务器和WASM演示
- **链接**：[crates.io](https://crates.io/crates/truss-image/0.9.0)

## 7. RustPix
- **功能**：提供颜色反转、色相旋转等功能的图像处理工具
- **使用方式**：通过命令行运行 `rustpix <input_image> <output_image> [options]`
- **链接**：[GitHub](https://github.com/rubendd/RustPix)

# Rust中的远程桌面开源项目

## RustDesk
- **功能**：开源远程桌面应用，作为TeamViewer的替代品
- **特点**：
  - 完全开源，基于AGPL-3.0协议
  - 跨平台支持（Windows、macOS、Linux、Android、iOS）
  - 支持自托管服务器
  - 安全可控，通信加密
  - 带宽高效，仅需2-3M即可流畅1080P
  - 支持文件传输
- **链接**：
  - [GitHub](https://github.com/RustDesk/RustDesk)
  - [官网](https://www.rustdesk.com.cn/)

RustDesk是目前最成熟的Rust远程桌面解决方案，提供了与商业软件相媲美的功能，同时保持开源和自由的特性。