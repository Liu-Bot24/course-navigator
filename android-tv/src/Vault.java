package dev.liuqi.coursenavigator.tv;

import android.content.*;
import android.security.keystore.*;
import android.util.Base64;
import java.security.*;
import java.util.*;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;
import org.json.*;

final class Vault {
    private static final String ALIAS="CourseNavigatorTV.SMB.v1";
    private final SharedPreferences prefs;
    Vault(Context c){prefs=c.getSharedPreferences("library",Context.MODE_PRIVATE);}
    private SecretKey key(boolean create)throws Exception{
        KeyStore ks=KeyStore.getInstance("AndroidKeyStore");ks.load(null);
        if(ks.containsAlias(ALIAS))return (SecretKey)ks.getKey(ALIAS,null);
        if(!create)throw new GeneralSecurityException("Key unavailable");
        KeyGenerator gen=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore");
        gen.init(new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256).build());
        return gen.generateKey();
    }
    static String keyOf(String s){
        try{
            byte[] b=MessageDigest.getInstance("SHA-256").digest(s.getBytes("UTF-8"));
            StringBuilder h=new StringBuilder(64);
            for(byte n:b)h.append(Character.forDigit((n>>4)&15,16)).append(Character.forDigit(n&15,16));
            return h.toString();
        }catch(Exception e){throw new IllegalStateException(e);}
    }
    LibrarySource current()throws Exception{
        String payload=prefs.getString("entry",null);
        if(payload==null)return null;
        byte[] b=Base64.decode(payload,Base64.NO_WRAP);
        Cipher c=Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE,key(false),new GCMParameterSpec(128,b,0,12));
        byte[] clear=c.doFinal(b,12,b.length-12);
        try{return LibrarySource.from(new JSONObject(new String(clear,"UTF-8")));}
        finally{Arrays.fill(clear,(byte)0);}
    }
    void save(LibrarySource source)throws Exception{
        Cipher c=Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE,key(true));
        byte[] plain=source.json().toString().getBytes("UTF-8");
        try{
            byte[] encrypted=c.doFinal(plain), iv=c.getIV();
            if(iv.length!=12)throw new GeneralSecurityException("Unexpected IV");
            byte[] buf=Arrays.copyOf(iv,iv.length+encrypted.length);
            System.arraycopy(encrypted,0,buf,iv.length,encrypted.length);
            if(!prefs.edit().putString("entry",Base64.encodeToString(buf,Base64.NO_WRAP)).commit())
                throw new java.io.IOException("Cannot save settings");
        }finally{Arrays.fill(plain,(byte)0);}
    }
    void forget(){prefs.edit().remove("entry").apply();}
}
