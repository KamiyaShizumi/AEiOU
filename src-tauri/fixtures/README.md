# 合成媒体夹具

两个文件由本地绘图生成，用于验证 Windows WIC 缩放。JPEG 是带 EXIF 方向 6 的渐进式 JPEG。PNG 是透明的静态 RGBA 图片。夹具没有真实照片、设备标识、地理位置或用户路径。

`generate_live_photo.py` 生成 Live Photo 标识核对夹具。它用既有合成肖像写出带 Apple MakerNote 的 JPEG，并用 FFmpeg 生成包含同一合成 UUID 的纯色视频及不同 UUID 的对照视频。两份 MOV 均包含视频帧。夹具只验证配对标识和原件传输，未加入 Apple Photos 导入所需的时间轨元数据。生成需要 Pillow 和 FFmpeg，运行 AEiOU 无需它们。

`generate_heic_live_photo.py` 用 FFmpeg 生成一帧 128×96 的 HEVC 纯色图，分别封装有主图 EXIF 和无 EXIF 的 HEIC。带 EXIF 的 HEIC 与 `synthetic-live-unmatched.mov` 共享合成资产标识。两份 HEIC 都通过 FFmpeg 实际解码。生成工具仅用于夹具，AEiOU 的核对功能只解析元数据。

同一脚本生成 `synthetic-rotated.heic`。编码图像为 320 × 224，四象限分别为红、绿、蓝、黄，容器声明逆时针旋转 90 度。转换验收核对 224 × 320 输出的四个色块位置。
