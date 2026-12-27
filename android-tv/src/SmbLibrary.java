package dev.liuqi.coursenavigator.tv;

import com.hierynomus.msdtyp.AccessMask;
import com.hierynomus.mssmb2.SMB2CreateDisposition;
import com.hierynomus.mssmb2.SMB2CreateOptions;
import com.hierynomus.mssmb2.SMB2ShareAccess;
import com.hierynomus.security.bc.BCSecurityProvider;
import com.hierynomus.smbj.SMBClient;
import com.hierynomus.smbj.SmbConfig;
import com.hierynomus.smbj.auth.AuthenticationContext;
import com.hierynomus.smbj.auth.NtlmAuthenticator;
import com.hierynomus.smbj.connection.Connection;
import com.hierynomus.smbj.share.DiskShare;
import com.hierynomus.smbj.share.File;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.TimeUnit;
import org.json.JSONObject;

/** Each operation owns a connection, closed when the screen finishes loading or playback ends. */
final class SmbLibrary implements AutoCloseable {
    private final SMBClient client;
    private final DiskShare share;
    final LibrarySource source;

    SmbLibrary(LibrarySource source) throws IOException {
        this.source = source;
        SmbConfig cfg = SmbConfig.builder()
            .withSecurityProvider(new BCSecurityProvider())
            .withAuthenticators(new NtlmAuthenticator.Factory())
            .withSigningRequired(true).withDfsEnabled(false)
            .withTimeout(14, TimeUnit.SECONDS).withSoTimeout(24, TimeUnit.SECONDS)
            .withReadBufferSize(512 * 1024).build();
        client = new SMBClient(cfg);
        try {
            Connection c = client.connect(source.host, source.port);
            AuthenticationContext auth = source.user.isEmpty() ? AuthenticationContext.guest()
                    : new AuthenticationContext(source.user, source.password.toCharArray(), null);
            share = (DiskShare) c.authenticate(auth).connectShare(source.share);
        } catch (IOException | RuntimeException | LinkageError e) {
            client.close();
            throw e;
        }
    }

    File open(String path) {
        return share.openFile(LibrarySource.safe(path).replace('/', '\\'),
            EnumSet.of(AccessMask.FILE_READ_DATA, AccessMask.FILE_READ_ATTRIBUTES),
            null, SMB2ShareAccess.ALL, SMB2CreateDisposition.FILE_OPEN,
            EnumSet.of(SMB2CreateOptions.FILE_NON_DIRECTORY_FILE));
    }

    JSONObject json(String relative) throws Exception {
        try (File f = open(source.inside(relative))) {
            long size = f.getFileInformation().getStandardInformation().getEndOfFile();
            if (size < 2 || size > 16 * 1024 * 1024) throw new IOException("Record size");
            byte[] buf = new byte[(int)size];
            for (int pos = 0; pos < buf.length;) {
                int n = f.read(buf, pos, pos, Math.min(262144, buf.length - pos));
                if (n <= 0) throw new EOFException();
                pos += n;
            }
            if(relative.startsWith("records/")){
                String digest=Vault.keyOf(new String(buf,StandardCharsets.UTF_8));
                if(!relative.equals("records/"+digest+".json"))throw new IOException("Invalid revision");
            }
            return new JSONObject(new String(buf, StandardCharsets.UTF_8));
        }
    }

    public void close() { client.close(); }
}
