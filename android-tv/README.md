# 课程导航 · Android TV

在电视上浏览 NAS 中心库，边看视频边读字幕、时间轴、大纲、导览、解读和回顾。课程文件只通过 SMB 读取。电视不运行桌面后端，也不修改共享目录。详见[连接与遥控器操作](../docs/center-and-tv.md)。

## 下载安装

在 Android 8.0 及以上的电视上安装 [课程导航 TV 1.1.2](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-TV-1.1.2.apk)。[校验文件](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-TV-1.1.2.apk.sha256)与安装包同版。首次打开后按[连接说明](#连接)填写 SMB 信息。只读访问共享目录即可，无需让电脑保持运行或在 NAS 上部署网页服务。

如果你此前用自己的密钥签过 APK，请沿用该密钥[自行构建](#构建)更新。Android 只允许签名匹配的应用直接覆盖安装。

## 边看边读

在课程列表按左键选专辑，按右键查看完整课名和概览。长概览可用上下键翻页。左键或返回键回到原来的课。

分屏时字幕显示在画面下方。按右键读资料，按左键回视频。要调整进度，在视频区按一次下键，选中进度条后用左右键快退或快进。按确定回到视频。全屏播放时可直接用左右键调进度。

在视频区按两次下键即可看到全屏、倍速、画面字幕和放大资料。选择「放大资料」加宽右栏，再选「标准分屏」即可恢复。电视会记住上次选择的布局和资料栏目。

按上键进入资料栏，左右选择栏目，按下键进入正文。解读和回顾会随播放切换段落，长段根据段内进度翻页。金色是段标题，青色是段内小标题。整课导览和没有时间标记的旧资料可以自由翻阅。

## 用字幕选句和复听

1. 按上键选「字幕」，再按下键进入字幕正文。上下选句，按确定从这句播放。焦点留在所选句上，再按确定即可复听，按下键继续选下一句。特别长的句子可以先翻完本句的后续页。
2. 有译文时，在字幕正文按右键轮换双语、原文和译文。画面下方的字幕单独在「画面字幕」里设置，两处的选择会分别记住。缺译的句子会标明「本句仅原文」。
3. 手动浏览或跳转后，按一次返回恢复自动跟随，再按一次返回回到视频。想暂停时保留阅读位置，直接按左键回视频，按确定暂停，再按右键继续阅读。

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

用 JDK 和 `org.json:json:20250517` 的 JAR 验证路径、目录顺序、字幕对齐、学习材料分段和翻页时机。下面的命令适用于 PowerShell，先把 JSON_JAR 指向该 JAR。

```powershell
javac --release 8 -encoding UTF-8 -cp $env:JSON_JAR -d output/tv/classes android-tv/src/LibrarySource.java android-tv/src/Courses.java android-tv/src/StudyText.java android-tv/test/LibraryTest.java
java -cp "output/tv/classes;$env:JSON_JAR" dev.liuqi.coursenavigator.tv.LibraryTest
```
