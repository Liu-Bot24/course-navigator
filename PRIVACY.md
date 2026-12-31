# Privacy

[中文](#隐私说明) | [English](#privacy-notes)

## 隐私说明

Course Navigator 是本地运行的学习工具。默认情况下，网页应用和 API 都监听在 `127.0.0.1`，项目不包含由维护者运营的云端服务，也不包含产品分析或遥测上报。

### 本地保存的数据

Course Navigator 会在你的电脑上保存：

- 课程资料 Workspace：课程记录、字幕、AI 学习材料、导入的视频文件和下载的视频缓存。
- 本地运行数据目录：字幕提取文件、ASR 中间文件、本地设置和任务过程文件。
- 你配置的 API Key、模型地址、搜索服务地址、在线 ASR 服务地址等本地配置。

这些文件由你本机管理。请不要把包含 API Key、cookies、私有视频或课程资料的目录分享给不可信的人。

### 发送到外部服务的数据

启用中心库后，已选课程的资料、来源链接、视频或共享内相对路径会写入你选择的 NAS。同步偏好保存在每台电脑上，模型配置和浏览器登录文件不参与同步。删除本地课程不会自动删除 NAS 副本和历史版本。请限制共享目录的访问权限。

选「NAS」时，新增的课程资料、上传和缓存的视频直接写入 NAS。服务访问密钥、证书、NAS 的模型配置和主动导入的 Cookie 存在服务私有卷中。启动器把服务地址、连接密钥和公开 CA 证书保存在仅当前用户可读的配置文件里。通过启动器打开时，本机回环端口只在使用期间转发浏览器请求。请使用可信的个人电脑。NAS 上移除课程会保留历史版本和视频原件。

在启动器选中 NAS 时，电脑会主动连接该 NAS，接收转写任务。NAS 默认把需要识别的音频发给打开网页的电脑。直接访问 NAS 的网页时，其他已连接的空闲电脑也可接收音频。临时音频随任务结束清理，识别模型留在电脑上，字幕存回 NAS。只在信任的电脑上连接。选择「ASR 接口」会改用你指定的服务。

通过启动器为 NAS 获取视频时，选择「本机浏览器」会由这台电脑访问网站，再把获取的字幕或媒体发给 NAS。浏览器的 Cookie 留在电脑上。使用 YouTube 文字稿时，桌面端通过系统辅助功能读取所选浏览器中与当前视频匹配的文字稿，无需浏览器扩展。

批准 Agent 配对后，助手可以查看当前课程库的目录，并在处理任务时读取所需的字幕、课程信息和学习材料。助手使用的模型服务可能收到这些内容，具体取决于助手的配置。请只批准可信的助手。可在「连接 Agent」中撤销授权。

Android TV 直接读取 SMB，保存的连接信息由 Android 密钥库保护。播放位置和显示偏好留在电视本机。选择「忘记此连接」可移除保存的连接。播放在线课程时，电视会访问视频所在的网站。

只有在你启用对应功能时，Course Navigator 才会把数据发送到外部服务：

- 视频提取和下载会访问你输入的视频页面，并可能按你的选择使用浏览器登录状态或 cookies 文件。
- AI 翻译、学习材料生成和 ASR 校正会把相关字幕文本、课程标题、视频元数据和你提供的参考信息发送给你配置的模型服务。
- 在线 ASR 会把从视频中提取的音频片段发送给你配置的语音识别服务。
- 搜索辅助 ASR 校正会把搜索查询发送给你配置的 Tavily 或 Firecrawl 服务。

请只处理你有权使用的视频、字幕和课程资料，并选择你信任的模型、ASR 和搜索服务提供方。

### 删除数据

你可以在课程库里删除课程。删除课程会移除该课程记录和相关视频缓存。本地运行数据目录中的过程文件也可以由你在本机删除；删除后，相关过程缓存会丢失，但应用可以继续启动并重新生成需要的文件。

## Privacy Notes

Course Navigator is a locally run study tool. By default, the web app and API listen on `127.0.0.1`. The project does not include a hosted service operated by the maintainer, product analytics, or telemetry reporting.

### Data Stored Locally

Course Navigator stores these files on your machine:

- Course workspace: course records, subtitles, AI study material, imported video files, and downloaded video caches.
- Local runtime data directory: subtitle extraction files, ASR work files, local settings, and task work files.
- Local configuration such as API keys, model endpoints, search endpoints, and online ASR endpoints.

You control these files on your own machine. Do not share directories that contain API keys, cookies, private videos, or course material with people you do not trust.

### Data Sent To External Services

When you enable sync, your NAS receives the selected course material, source URLs, video files or paths relative to the share. Decisions stay on each computer. Model settings and browser login files are excluded. Deleting a local course does not delete NAS copies or historical revisions. Restrict access to the share.

With the NAS source selected, the server writes courses, uploads and cached videos directly to the NAS. The service stores access credentials, certificates, model settings and explicitly imported cookies in a private volume. The launcher saves the service address, access key and public CA certificate in a per-user configuration file. It uses a loopback port while connecting the browser to the NAS. Use a trusted computer. Removing a course from the NAS index preserves revisions and original videos.

When you select the local browser for NAS media retrieval in the launcher, the computer accesses the website and sends the resulting subtitles or media to the NAS. Browser cookies stay on the computer. For a YouTube transcript, the desktop app uses system accessibility features to read the matching transcript in the selected browser. It requires no browser extension.

An approved agent can list the selected library and read the subtitles, course information and study material needed for a task. Its model provider may receive this content depending on the agent’s configuration. Approve only agents you trust. You can revoke access in the launcher’s agent panel.

Android TV reads SMB directly. Android Keystore protects saved connection details. Playback positions and display preferences stay on the TV. Use the forget option to remove a saved connection. Online playback contacts the video host.

Course Navigator sends data to external services only when you enable the related feature:

- Video extraction and download access the video page you entered and may use browser login state or a cookies file when you choose that mode.
- AI translation, study generation, and ASR correction send relevant transcript text, course titles, video metadata, and your reference notes to the model provider you configured.
- With the NAS source selected, the launcher connects to that NAS for transcription. When speech recognition is needed, the NAS sends compressed audio to the computer that opened the web app. Direct NAS browser sessions may use another connected, idle computer. Temporary audio is cleared when the job ends. The model stays on the computer and captions return to the NAS. Only connect trusted computers.
- Choosing ASR API sends extracted audio segments to the speech-to-text provider you configured.
- Search-assisted ASR correction sends search queries to the Tavily or Firecrawl service you configured.

Only process videos, subtitles, and course material you have the right to use, and choose model, ASR, and search providers you trust.

### Deleting Data

You can delete a course from the course library. Deleting a course removes the course record and related video cache. You can also delete the local runtime data directory on your machine; process caches will be lost, but the app can start again and recreate needed files.
