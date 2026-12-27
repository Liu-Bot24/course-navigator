# 课程导航 · Android TV

在电视上浏览 NAS 中心库、播放视频、按时间轴和字幕复习。课程文件只通过 SMB 读取。电视不运行桌面后端，也不修改共享目录。详见[连接与遥控器操作](../docs/center-and-tv.md)。

## 构建

需要 JDK 17 以上、Python 3.9 以上、Android SDK Platform 36 和 Build Tools 35.0.0。先把 ANDROID_HOME 设为本机 SDK 目录，在仓库根目录运行以下命令。

```powershell
python android-tv/build.py
```

构建程序按 `libraries.json` 下载并校验固定版本的依赖。输出为 `output/tv/CourseNavigatorTV-unsigned.apk`。安装前用自己的 Android 签名密钥和 SDK 的 apksigner 签名。后续更新应沿用相同密钥并递增版本号。安装包不含家庭地址和 SMB 账号。

## 连接

从电视应用页打开「课程导航」，输入 SMB 地址、用户名和密码。建议创建仅可读取中心库和关联视频目录的账号。只有访问并解析中心库成功后才会保存连接。换库失败会保留上一次可用的连接。

「从电脑安全配对」仅用于已授权 ADB 的私有部署。选中配对后才开放本机套接字，退出或超时会关闭。正常使用时不需要电脑保持在线。

## 本地测试

用 JDK 和 `org.json:json:20250517` 的 JAR 验证路径、目录顺序和字幕对齐。下面的命令适用于 PowerShell，先把 JSON_JAR 指向该 JAR。

```powershell
javac --release 8 -encoding UTF-8 -cp $env:JSON_JAR -d output/tv/classes android-tv/src/LibrarySource.java android-tv/src/Courses.java android-tv/test/LibraryTest.java
java -cp "output/tv/classes;$env:JSON_JAR" dev.liuqi.coursenavigator.tv.LibraryTest
```
