package dev.liuqi.coursenavigator.tv;

import android.net.Uri;
import androidx.media3.common.C;
import androidx.media3.datasource.BaseDataSource;
import androidx.media3.datasource.DataSpec;
import com.hierynomus.smbj.share.File;
import java.io.*;

// ExoPlayer requests frequent tiny sample reads. Fetch bounded blocks from SMB,
// each random access starts a new session at the requested byte offset.
final class MediaReader extends BaseDataSource {
    private final LibrarySource source;
    private final String path;
    private final byte[] block = new byte[256*1024];
    private int from, count;
    private long position, remaining;
    private Uri uri;
    private SmbLibrary smb;
    private File file;

    MediaReader(LibrarySource source,String path){
        super(true);this.source=source;this.path=source.movie(path);
    }
    @Override public long open(DataSpec spec)throws IOException {
        transferInitializing(spec);
        try{
            smb=new SmbLibrary(source);
            file=smb.open(path);
            long size=file.getFileInformation().getStandardInformation().getEndOfFile();
            position=spec.position;
            if(position>size)throw new EOFException();
            remaining=size-position;
            if(spec.length!=C.LENGTH_UNSET)remaining=Math.min(spec.length,remaining);
            uri=spec.uri;
            from=count=0;
            transferStarted(spec);
            return remaining;
        } catch(IOException | RuntimeException | LinkageError e){
            close(); throw new IOException("SMB open failed",e);
        }
    }
    @Override public int read(byte[] target,int offset,int len)throws IOException{
        if(len==0)return 0;
        if(remaining==0)return C.RESULT_END_OF_INPUT;
        if(from==count){
            try{count=file.read(block,position,0,(int)Math.min(remaining,block.length));}
            catch(RuntimeException ex){throw new IOException("SMB read failed",ex);}
            if(count<=0)throw new EOFException();
            from=0;
        }
        int n=Math.min(len,count-from);
        System.arraycopy(block,from,target,offset,n);
        position+=n;from+=n;remaining-=n;
        bytesTransferred(n);
        return n;
    }
    @Override public Uri getUri(){return uri;}
    @Override public void close(){
        try{if(file!=null)file.close();}catch(Exception ignored){}
        try{if(smb!=null)smb.close();}catch(Exception ignored){}
        file=null;smb=null;
        if(uri!=null){uri=null;transferEnded();}
    }
}
