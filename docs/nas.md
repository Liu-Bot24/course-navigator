# 在 NAS 上使用课程导航

## 选择课程来源

新安装默认使用本机。要显示 NAS 和同步入口，点右上角「启动器设置」，打开「启用 NAS」。用过 NAS 或已配置共享中心库的电脑升级后会保留原选择。

关掉「启用 NAS」会切回本机并断开启动器与 NAS 的连接，隐藏来源切换和同步按钮。已保存的地址、登录信息和同步选择会保留，重新开启后可继续使用。切换前请保存编辑并完成进行中的任务。

| 想做的事 | 启动器操作 | 资料保存位置 |
| --- | --- | --- |
| 单机使用、离线学习或使用电脑的本地 ASR | 点「启动」。已启用 NAS 时，先切回「本机」 | 这台电脑的工作区 |
| 直接使用中心库 | 选「NAS」，点「打开课程库」 | NAS 中心库 |
| 在两边留副本 | 点「同步」或「手动同步」，检查方向再确认 | 只传输选中的差异 |

每台电脑会记住自己的选择。本机模式和 [SMB 同步](center-and-tv.md) 可独立使用。直接连接 NAS 时，浏览器会显示「NAS 中心库」。上传视频、保存字幕、生成资料和调整专辑后，其他设备刷新即可看到变化。电视仍通过 SMB 只读访问。

切换前保存编辑，等当前任务完成。本机服务运行中时，先点「停止」。断网后可以明确切回「本机」，只有已保存到本机的内容可离线使用。本机模式沿用原来的启动同步选择。NAS 模式只在点击「手动同步」时比较本机和共享目录，比较需要已挂载的 SMB 共享。

## 连接已有的 NAS 服务

在「NAS → 连接设置」中填写完整的 HTTPS 地址、服务访问密钥。使用自建证书时选取服务的公开 CA 证书，再点「验证并保存」。只有当前用户可以读取启动器保存的连接文件。改变服务地址后需要重新输入密钥。请通过私有渠道取得密钥和证书，核对证书来源。

「打开课程库」通过启动器内的本机回环连接访问 NAS。使用期间保持启动器运行，关闭主窗口后可继续使用托盘或菜单栏。退出启动器会断开这个浏览器连接，NAS 上的服务继续运行。已信任服务证书的浏览器也可直接访问 NAS 地址并用密钥登录。仅在可信设备上登录，浏览器会话最多保留 14 天，容器重启后失效。

### 视频和转写

- 点「导入视频 → 从电脑上传」可以选择多个视频。上传期间保持网页打开。选择「选择 NAS 视频」会直接引用媒体目录里的文件，原文件应保留在原位。
- 从新版启动器打开 NAS 课程库后，「提取登录」默认选「本机浏览器」。打开 YouTube 或哔哩哔哩的视频链接，确认旁边选中了已登录的浏览器，点「获取字幕」或缓存视频。电脑负责获取内容，NAS 保存结果。浏览器 Cookie 留在电脑上。其他网站使用公开访问。
- 如果浏览器禁止读取登录状态，可以改选另一款已登录的浏览器。网站允许公开访问时，电脑也会尝试匿名获取。直接在浏览器中打开 NAS 地址时，仅支持由 NAS 公开访问或使用「已导入的 Cookie」。手动导入的 Cookie 会保存在 NAS 上。
- YouTube 在线播放使用网页里的嵌入播放器。网页只向播放器发送站点来源，页面路径和查询参数不会随来源发送。若播放器要求验证登录，请在当前浏览器中登录 YouTube，或在缓存完成后播放 NAS 视频。
- 「字幕来源」默认选「原字幕优先」。找不到原字幕时，按所选访问方式获取音频，交给电脑上的 Whisper 转写。选「电脑转写」可以跳过原字幕，直接识别语音。首次使用会按需下载约 148 MB 的模型，已有模型会直接复用。
- 电脑启动器选中「NAS」后会自动连接。通过启动器打开网页时，由打开网页的电脑转写。直接用浏览器访问 NAS 时，由一台在线、已连接的空闲电脑接手。电脑只接收压缩音频和语言信息，回传带时间戳的字幕，无需挂载共享或同步课程库。关掉启动器窗口后，托盘或菜单栏仍可保持连接。退出程序或切回本机就会停止。
- 电脑未连接或中途退出时，请启动客户端并选择「NAS」，重新打开课程库，点击「获取字幕」。也可以在 NAS 网页里把「字幕来源」改成「ASR 接口」，再点「获取字幕」。已有字幕仍需确认才会替换。
- 选「ASR 接口」时，NAS 直接把音频发送给选定的转写服务，不要求启动桌面端。可以使用预设服务，也可在模型设置中填写兼容 OpenAI 的局域网或在线服务。地址可为 /v1 或完整的 /audio/transcriptions 路径。无认证的自定义服务可以留空密钥。
- 接口需接收 multipart 音频并返回分段或词级时间戳、SRT 或 VTT。只有纯文本的响应无法定位到视频。仅在电脑上运行的接口需要该电脑在线。
- 模型和 ASR 使用 NAS 自己的设置。每台电脑的模型配置保持独立。手动同步不会复制登录与模型设置。

### 保存、冲突与删除

课程记录和专辑仍使用原中心库的 catalog.json 与 records 版本文件。上传和缓存保存在该库的 downloads 目录。原有 videos 目录仍可读。旧页面保存同一门课的变更时若版本不符，会提示刷新。请先保留尚未提交的编辑，再重新核对。

在 NAS 模式删除课程会将其从共享目录索引中移除。解除关联或移除课程会保留视频文件和旧版本，便于恢复并保护其他引用。移除索引不会释放视频占用的空间。请保留独立备份。

## 自行部署

以下示例适用于有 Docker Compose 的 x86-64 Linux NAS。使用已有的 v1 中心库。首次建立中心库时先从桌面端按需同步一门课。服务在找不到有效目录或索引时会拒绝启动。保持中心库目录和外链视频目录彼此独立，二者都应在同一个共享根目录下。

1. 在 NAS 上导入或自行构建镜像。两种方式任选其一。

**导入发布镜像**。下载 [0.2.6 Linux x86-64 镜像](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-nas-linux-amd64.tar.gz) 和[对应校验文件](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-nas-linux-amd64.tar.gz.sha256)，放在同一目录后执行以下命令。核对成功后再导入。

```sh
sha256sum -c Course.Navigator-0.2.6-nas-linux-amd64.tar.gz.sha256 && docker load -i Course.Navigator-0.2.6-nas-linux-amd64.tar.gz
```

首次部署时下载同版的 [compose.yaml](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/compose.yaml)，从第 2 步开始配置。已有服务请保留原有的 `.env`、目录挂载和私有卷，仅将原配置的 `services.app.image` 更新为 `course-navigator:0.2.6`。确认任务已结束，再运行 `docker compose config` 检查配置，用 `docker compose up -d --no-build` 更新服务。升级无需再次初始化私有卷。

**从源码构建**。在 0.2.6 源码根目录执行以下命令。也可以在另一台 x86-64 电脑上构建，再用 Docker 的 save 和 load 将镜像送至 NAS。

```sh
npm ci
npm run build
docker build -f deploy/nas/Dockerfile -t course-navigator:0.2.6 .
node scripts/test-nas-media.mjs course-navigator:0.2.6
```

最后一条命令用临时容器离线检查在线提取器、QuickJS 和 FFmpeg。它保留只读文件系统和临时目录的 `noexec` 限制，不挂载课程库。如果旧镜像提示 `libz.so.1: failed to map segment`，请用新版 Dockerfile 重建镜像，测试通过后再更新容器。

如果 Docker 下载提取器超时，可将 [同版本的 yt-dlp_linux.zip](https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_linux.zip) 单独放在一个目录中，给上面的 `docker build` 增加 `--build-context yt-dlp-archive=/path/to/directory`。两种方式都会在解压前校验 SHA-256。

2. 首次部署时，在 NAS 的专用目录放置 [compose.yaml](../deploy/nas/compose.yaml) 与 `.env`。下面各项都要替换成实际值。地址使用固定局域网 IPv4。共享根应是 Docker 实际可见的绝对路径，另外两项与中心库记录中的相对路径一致。

```dotenv
NAS_ADDRESS=192.0.2.10
SHARE_ROOT=/srv/media
CENTER_REL=Study/Course Navigator
MEDIA_REL=Study/Lessons
```

如果同一条链接在电脑上能打开，在 NAS 容器里却连接超时，请先比较两边的域名解析结果。确认是 DNS 差异后，可以只在 `services.app.dns` 中填写该网络可用的 DNS 服务器地址，再重新创建这个容器。

3. 在 NAS 该目录校验挂载。仅在全新部署时创建私有卷并初始化，最后一个参数换成上一步的地址。

```sh
docker compose config
docker volume create course-navigator-private
docker run --rm --network none -v course-navigator-private:/private --entrypoint sh course-navigator:0.2.6 /app/init.sh 192.0.2.10
docker compose up -d --no-build
docker compose ps
```

4. 从私有卷安全取得 access.key 和公开证书 ca.crt，按上文连接。默认服务端口为 15173。请将访问限制在可信局域网，不做公网端口转发。具备访问密钥的设备可读写整个库并使用已配置的模型。保护私有卷中的所有文件，尤其是 ca.key、server.key、access.key、settings.env 和 Cookie。仅对外链媒体目录授予只读访问。中心库和私有卷需要可写。
5. 自建证书与指定的地址绑定，服务在启动和每日首次连接时检查有效期，剩余不足 30 天时用卷内的专用 CA 续签。保留私有卷即可沿用证书、访问密钥和模型设置。升级时使用相同挂载更新该服务的镜像。停用时先切回本机，再在专用目录执行 `docker compose down`。中心库、私有卷、电视 SMB 读取均可保留。
