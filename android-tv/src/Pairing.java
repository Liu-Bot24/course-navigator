package dev.liuqi.coursenavigator.tv;

import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.util.Base64;
import java.io.*;
import java.security.*;
import java.security.spec.MGF1ParameterSpec;
import java.util.Arrays;
import javax.crypto.*;
import javax.crypto.spec.*;
import org.json.JSONObject;

// Only active on the pairing screen. No IP listener, shared file or Intent extra.
final class Pairing implements AutoCloseable {
    interface Events {
        void ready(String fingerprint);
        void received(LibrarySource source);
        void failed();
    }
    private volatile LocalServerSocket socket;
    private volatile boolean closed;
    void start(Events events){
        new Thread(()->{
            try {
                KeyPairGenerator gen=KeyPairGenerator.getInstance("RSA");gen.initialize(2048);
                KeyPair pair=gen.generateKeyPair();
                byte[] pub=pair.getPublic().getEncoded();
                String id=Vault.keyOf(Base64.encodeToString(pub,Base64.NO_WRAP)).substring(0,16);
                socket=new LocalServerSocket("dev.liuqi.coursenavigator.tv.setup");
                if(closed)return;
                events.ready(id);
                try(LocalSocket channel=socket.accept()){
                    channel.setSoTimeout(15000);
                    int uid=channel.getPeerCredentials().getUid();
                    if(uid!=2000&&uid!=0)throw new SecurityException("ADB required");
                    DataOutputStream out=new DataOutputStream(channel.getOutputStream());
                    out.writeInt(pub.length);out.write(pub);out.flush();
                    DataInputStream in=new DataInputStream(channel.getInputStream());
                    byte[] wrapped=new byte[256],iv=new byte[12];
                    in.readFully(wrapped);in.readFully(iv);
                    int size=in.readInt();if(size<17||size>8192)throw new IOException();
                    byte[] cipher=new byte[size];in.readFully(cipher);
                    Cipher r=Cipher.getInstance("RSA/ECB/OAEPPadding");
                    r.init(Cipher.DECRYPT_MODE,pair.getPrivate(),new OAEPParameterSpec("SHA-256","MGF1",MGF1ParameterSpec.SHA256,PSource.PSpecified.DEFAULT));
                    byte[] key=r.doFinal(wrapped);
                    Cipher a=Cipher.getInstance("AES/GCM/NoPadding");
                    a.init(Cipher.DECRYPT_MODE,new SecretKeySpec(key,"AES"),new GCMParameterSpec(128,iv));
                    Arrays.fill(key,(byte)0);
                    byte[] plain=a.doFinal(cipher);
                    try{
                        LibrarySource s=LibrarySource.from(new JSONObject(new String(plain,"UTF-8")));
                        if(!closed)events.received(s);
                    }finally{Arrays.fill(plain,(byte)0);}
                }
            }catch(Exception e){if(!closed)events.failed();}
            finally{close();}
        },"local-setup").start();
    }
    public void close(){
        closed=true;
        try{if(socket!=null)socket.close();}catch(IOException ignored){}
    }
}
