package dev.liuqi.coursenavigator.tv;

import java.net.URI;
import java.util.Locale;
import org.json.JSONObject;

/** A server origin is never taken from a course record. */
final class LibrarySource {
    final String address, host, share, folder, user, password;
    final int port;

    LibrarySource(String address, String user, String password) {
        String s = address.trim().replace('\\', '/');
        if (s.startsWith("//")) s = "smb:" + s;
        if (!s.startsWith("smb://")) throw new IllegalArgumentException("请填写 smb://主机/共享名/课程目录");
        URI u = URI.create(s.replace(" ", "%20"));
        if (u.getHost() == null || u.getRawUserInfo() != null || u.getRawQuery() != null ||
                u.getFragment() != null || u.getPort() == 0 || u.getPort() > 65535)
            throw new IllegalArgumentException("请检查共享地址，账号和密码需单独填写");
        String path = u.getPath().replaceAll("^/+|/+$", "");
        String[] parts = safe(path).split("/", 2);
        host = u.getHost().toLowerCase(Locale.ROOT);
        port = u.getPort() == -1 ? 445 : u.getPort();
        share = parts[0];
        folder = parts.length > 1 ? parts[1] : "";
        this.address = "smb://" + host + (port == 445 ? "" : ":" + port) + "/" + path;
        this.user = user.trim();
        this.password = password;
    }

    static String safe(String path) {
        if (path == null || path.isEmpty() || path.length() > 2048 || path.indexOf('\\') >= 0 ||
                path.indexOf(':') >= 0 || path.indexOf('\0') >= 0)
            throw new IllegalArgumentException("无效的共享文件路径");
        for (String part : path.split("/", -1)) {
            if (part.isEmpty() || part.trim().isEmpty() || part.endsWith(".") || part.endsWith(" ") ||
                    part.equals("..") || part.equals("."))
                throw new IllegalArgumentException("无效的共享文件路径");
        }
        return path;
    }

    String inside(String path) {
        return folder.isEmpty() ? safe(path) : folder + "/" + safe(path);
    }

    String movie(String path) {
        if (!safe(path).toLowerCase(Locale.ROOT).matches(".*\\.(mp4|m4v|mov|mkv|webm|avi|wmv)$"))
            throw new IllegalArgumentException("不支持的视频格式");
        return path;
    }

    static LibrarySource from(JSONObject obj) throws Exception {
        return new LibrarySource(obj.getString("address"), obj.optString("user"), obj.optString("password"));
    }

    JSONObject json() throws Exception {
        return new JSONObject().put("address", address).put("user", user).put("password", password);
    }
}
