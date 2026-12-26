using namespace System.Windows.Automation

# Run only on a disposable GitHub-hosted Windows ARM runner.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_ARCH -ne 'ARM64' -or
    [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64') {
    throw 'Requires a fresh GitHub-hosted Windows on Arm VM'
}
$root = Join-Path $env:RUNNER_TEMP 'CourseNavigator'
$support = Join-Path $env:APPDATA 'Course Navigator'
if ((Test-Path $root) -or (Test-Path $support)) { throw 'Expected a clean install' }
$setup = Start-Process "$env:RUNNER_TEMP/setup.exe" -ArgumentList "/S /D=$root" -WindowStyle Hidden -PassThru
if (!$setup.WaitForExit(120000) -or $setup.ExitCode -ne 0) { throw 'Installation failed' }
$tools = "$root/runtime-tools/windows-arm64"
$launcher = "$root/course-navigator-launcher.exe"
if ((Test-Path "$root/runtime-tools/windows") -or (Test-Path "$tools/asr/asr-worker-avx2.exe")) {
    throw 'Unexpected x64 tools'
}
# NSIS itself and its uninstaller are x86. The application and all media tools must be native.
$files = @(Get-Item $launcher) + @(Get-ChildItem $tools -Recurse -File -Include *.exe,*.dll)
foreach ($file in $files) {
    $bytes = [IO.File]::ReadAllBytes($file.FullName)
    $offset = [BitConverter]::ToInt32($bytes, 60)
    if ([BitConverter]::ToUInt16($bytes, $offset + 4) -ne 0xaa64) { throw "Not ARM64: $file" }
}
Write-Host "Installed $($files.Count) ARM64 executables and libraries"
$manifest = Get-Content "$tools/components.json" -Raw | ConvertFrom-Json
if ((& "$tools/extractor/yt-dlp.exe" --ignore-config --version) -ne $manifest.'yt-windows-arm64'.version) { throw 'yt-dlp version' }
if ((& "$tools/quickjs/qjs.exe" -e 'console.log(21*2)') -ne '42') { throw 'QuickJS evaluation' }
if ((& "$tools/asr/asr-worker.exe" --cpu) -ne 'portable') { throw 'ASR CPU selection' }
$ff = "$tools/ffmpeg/ffmpeg.exe"
if ((& $ff -hide_banner -protocols) -notcontains '  https') { throw 'Missing HTTPS support' }
if ((& $ff -L 2>&1 | Out-String) -notmatch 'Lesser General Public License') { throw 'FFmpeg license' }
if ((& $ff -hide_banner -encoders) -match '^ V..... [a-z0-9_]+ ') { throw 'Unexpected video encoder' }
Write-Host 'yt-dlp, QuickJS, ASR CPU selection and FFmpeg checks passed'

# Local synthetic voice, no user library, model keys or external media.
$wav = "$env:RUNNER_TEMP/lesson.wav"
$audio = New-Object -ComObject SAPI.SpFileStream
$voice = New-Object -ComObject SAPI.SpVoice
$audio.Open($wav, 3, $false)
try {
    $voice.AudioOutputStream = $audio
    [void]$voice.Speak('Welcome to the first lesson. Today we will learn how to read a map.')
} finally { $audio.Close() }
$media = "$env:RUNNER_TEMP/lesson.mp4"
& $ff -v error -i $wav -c:a aac $media
& $ff -v error -i $media -c:a libmp3lame "$env:RUNNER_TEMP/lesson.mp3"
& "$tools/ffmpeg/ffprobe.exe" -v error -show_entries format=duration $media
New-Item -ItemType Directory "$support/models","$support/workspace" | Out-Null
@{
    projectRoot=$support; workspaceDir="$support/workspace"; apiHost='127.0.0.1'
    apiPort=18000; webHost='127.0.0.1'; webPort=15173; openBrowserOnStart=$false
} | ConvertTo-Json | Set-Content "$support/launcher-config.json" -Encoding utf8NoBOM
$env:WEBVIEW2_USER_DATA_FOLDER = "$env:RUNNER_TEMP/LauncherWebView"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$app = Start-Process $launcher -WindowStyle Hidden -PassThru
try {
    $buttons = [PropertyCondition]::new([AutomationElement]::ControlTypeProperty, [ControlType]::Button)
    for ($i=0; $i -lt 40; $i++) {
        Start-Sleep -Seconds 1
        $app.Refresh()
        if ($app.HasExited) { throw "Launcher exited with code $($app.ExitCode)" }
        if (!$app.MainWindowHandle) { continue }
        $window = [AutomationElement]::FromHandle($app.MainWindowHandle)
        $controls = $window.FindAll([TreeScope]::Descendants, $buttons)
        $start = $controls | Where-Object { $_.Current.Name.Trim() -eq '启动' -and $_.Current.IsEnabled } | Select-Object -First 1
        if ($start) { break }
    }
    if (!$start) {
        Write-Host "Window: $($app.MainWindowTitle) / $($app.MainWindowHandle)"
        Write-Host "Buttons: $(($controls | ForEach-Object { $_.Current.Name }) -join ', ')"
        throw 'No enabled Start button in the launcher'
    }
    $start.GetCurrentPattern([InvokePattern]::Pattern).Invoke()
    $base = 'http://127.0.0.1:15173'
    for ($i=0; $i -lt 30; $i++) {
        Start-Sleep -Seconds 1
        try { if ((Invoke-RestMethod "$base/api/health" -TimeoutSec 3).ok) { break } } catch { }
    }
    if (!(Invoke-RestMethod "$base/api/health").ok) { throw 'Service not healthy' }
    if ((Invoke-WebRequest $base).Content -notmatch '<div id="root"') { throw 'Web app missing' }
    $item = Invoke-RestMethod "$base/api/local-videos" -Method Post -Form @{file=Get-Item $media}
    if (!$item.id -or $item.duration -le 0) { throw 'Media import failed' }
    $range = Invoke-WebRequest "$base/api/items/$($item.id)/video" -Headers @{Range='bytes=0-31'}
    if ($range.StatusCode -ne 206 -or $range.RawContentLength -ne 32) { throw 'Media range failed' }
    Write-Host 'Launcher, service, web app, import, duration and range checks passed'
    $body = @{url=$item.source_url; mode='normal'; subtitle_source='asr'; language='en'} | ConvertTo-Json
    $job = Invoke-RestMethod "$base/api/extract-jobs" -Method Post -ContentType application/json -Body $body
    for ($i=0; $i -lt 300; $i++) {
        Start-Sleep -Seconds 1
        $status = Invoke-RestMethod "$base/api/jobs/$($job.job_id)"
        if ($status.status -in 'succeeded','failed','cancelled') { break }
    }
    if ($status.status -ne 'succeeded') { throw ($status | ConvertTo-Json -Depth 3) }
    $saved = Invoke-RestMethod "$base/api/items/$($item.id)"
    if ($saved.transcript_source -ne 'asr' -or ($saved.transcript.text -join ' ') -notmatch 'lesson|welcome|map') {
        throw 'No matching local transcript'
    }
    Write-Host 'Whisper transcribed the synthetic lesson through the installed app'
} finally {
    if (Test-Path "$support/logs/launcher.log") { Get-Content "$support/logs/launcher.log" -Tail 15 }
    if ($app.HasExited) { Write-Host "Launcher exit code: $($app.ExitCode)" }
    if (!$app.HasExited) { $app.Kill($true) }
}
