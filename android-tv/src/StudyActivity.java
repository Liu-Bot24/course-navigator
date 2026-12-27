package dev.liuqi.coursenavigator.tv;

import android.app.*;
import android.content.SharedPreferences;
import android.graphics.*;
import android.net.Uri;
import android.os.*;
import android.text.StaticLayout;
import android.view.*;
import android.widget.FrameLayout;
import androidx.media3.common.*;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.exoplayer.*;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import org.json.JSONObject;
import java.util.*;
import static dev.liuqi.coursenavigator.tv.Courses.*;
import static android.view.KeyEvent.*;

public final class StudyActivity extends Activity {
    static final int PLAYER=0, COMMAND=1, TABS_ZONE=2, READING=3;
    static final float[] SPEEDS={1f,1.25f,1.5f,1.75f,2f,0.75f};
    static final String[] SPEED_LABELS={"1.0×","1.25×","1.5×","1.75×","2.0×","0.75×"};
    private final Handler main=new Handler(Looper.getMainLooper());
    private ExoPlayer player;
    private TextureView video;
    private StudyBoard board;
    private Lesson lesson;
    private LibrarySource source;
    private SharedPreferences prefs;
    private String id,rev,album,title,progressId;
    private String error="",message="正在读取课程…";
    private boolean firstFrame,paused,full,ended,foreground,loading,captionOn=true;
    private int zone=PLAYER,tab,control,speed,mode,nonce;
    private final int[] cursor=new int[TABS.length], scroll=new int[TABS.length];
    private long duration,pos,lastSave,lastControl;
    private float ratio=16f/9;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        Board.immersive(this);
        id=getIntent().getStringExtra("course");rev=getIntent().getStringExtra("revision");
        title=getIntent().getStringExtra("title");album=getIntent().getStringExtra("album");
        duration=getIntent().getLongExtra("duration",0);
        prefs=getSharedPreferences("watch",MODE_PRIVATE);
        FrameLayout root=new FrameLayout(this);root.setBackgroundColor(Color.BLACK);
        video=new TextureView(this);video.setOpaque(false);
        root.addView(video,new FrameLayout.LayoutParams(1,1));
        board=new StudyBoard();root.addView(board,new FrameLayout.LayoutParams(-1,-1));
        setContentView(root);board.requestFocus();
        root.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob)->{if(r-l!=or-ol||b-t!=ob-ot)resize();});
        speed=Board.clamp(prefs.getInt("speed",0),SPEEDS.length-1);
        if(saved!=null){pos=saved.getLong("position");paused=saved.getBoolean("paused");}
        load();
    }

    private void load(){
        if(loading)return;
        final int serial=++nonce;loading=true;error="";message="正在读取课程…";
        new Thread(()->{
            try{
                LibrarySource lib=new Vault(this).current();
                if(lib==null||!rev.matches("[0-9a-f]{64}"))throw new IllegalArgumentException();
                try(SmbLibrary smb=new SmbLibrary(lib)){
                    JSONObject data=smb.json("records/"+rev+".json");
                    if(!id.equals(data.getJSONObject("info").getString("id")))throw new IllegalStateException();
                    Lesson loaded=new Lesson(data);
                    main.post(()->{
                        if(isFinishing()||serial!=nonce)return;
                        loading=false;source=lib;lesson=loaded;
                        board.paginate(loaded);
                        progressId=Vault.keyOf(source.address+"/"+id);
                        if(pos==0)pos=prefs.getLong(progressId,0);
                        if(duration>0&&pos>=duration-2000)pos=0;
                        mode=loaded.bilingual?Board.clamp(prefs.getInt("subtitles",0),3):1;
                        captionOn=prefs.getBoolean("show",true);
                        if(!captionOn)mode=3;
                        for(int i=0;i<TABS.length;i++)if(!loaded.pages.get(i).isEmpty()){tab=i;break;}
                        message="";board.invalidate();if(foreground)startVideo();
                    });
                }
            }catch(Exception|LinkageError e){
                main.post(()->{if(serial==nonce){loading=false;fail("课程资料读取失败，按确定重试");}});
            }
        },"lesson").start();
    }
    private void resize(){
        if(board==null||board.getWidth()<1)return;
        float w=full?board.getWidth():742*board.scale,h=full?board.getHeight():417*board.scale;
        float cx=full?w/2:board.x0+411*board.scale,cy=full?h/2:board.y0+293.5f*board.scale;
        if(w/h>ratio)w=h*ratio;else h=w/ratio;
        FrameLayout.LayoutParams p=new FrameLayout.LayoutParams(Math.round(w),Math.round(h));
        p.leftMargin=Math.round(cx-w/2);p.topMargin=Math.round(cy-h/2);
        video.setLayoutParams(p);
    }
    private void fail(String text){
        error=text;message="";firstFrame=false;
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if(board!=null)board.invalidate();
    }
    private void startVideo(){
        if(lesson==null||player!=null)return;
        if(lesson.movie.isEmpty()&&lesson.direct.isEmpty()){
            fail("暂无可用视频，可继续阅读右侧资料");return;
        }
        firstFrame=false;error="";message="正在连接视频…";ended=false;lastControl=SystemClock.uptimeMillis();
        try{
            boolean online=lesson.movie.isEmpty();
            DataSource.Factory factory=online?
                new DefaultHttpDataSource.Factory().setAllowCrossProtocolRedirects(false).setUserAgent("Course Navigator TV"):
                ()->new MediaReader(source,lesson.movie);
            String loc=online?lesson.direct:"smb://library/video."+lesson.movie.substring(lesson.movie.lastIndexOf('.')+1);
            DefaultLoadControl buffers=new DefaultLoadControl.Builder().setBufferDurationsMs(8000,27000,750,1700)
                .setTargetBufferBytes(24*1024*1024).setPrioritizeTimeOverSizeThresholds(false).build();
            ExoPlayer p=new ExoPlayer.Builder(this).setLoadControl(buffers)
                .setAudioAttributes(AudioAttributes.DEFAULT,true)
                .setMediaSourceFactory(new DefaultMediaSourceFactory(factory)).build();
            player=p;
            p.setHandleAudioBecomingNoisy(true);p.setVideoTextureView(video);
            p.addListener(new Player.Listener(){
                @Override public void onRenderedFirstFrame(){if(player==p){firstFrame=true;message="";board.invalidate();}}
                @Override public void onVideoSizeChanged(VideoSize size){
                    if(size.width>0&&size.height>0){ratio=(float)size.width*size.pixelWidthHeightRatio/size.height;resize();}
                }
                @Override public void onPlaybackStateChanged(int state){
                    if(player!=p)return;
                    if(state==Player.STATE_READY){
                        message="";
                        if(p.getDuration()>0)duration=p.getDuration();
                    }else if(state==Player.STATE_BUFFERING){message="正在缓冲…";}
                    else if(state==Player.STATE_ENDED){
                        message="已看完，按确定重播";ended=true;save();
                    }
                    board.invalidate();
                }
                @Override public void onIsPlayingChanged(boolean active){
                    if(active)getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                    else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
                @Override public void onPlayerError(PlaybackException e){
                    if(player!=p)return;
                    android.util.Log.w("CourseTV","Media error "+e.getErrorCodeName());
                    fail(online?"在线地址已失效或无法播放，可在电脑端缓存后同步":"无法读取视频，按确定重试");
                }
            });
            p.setMediaItem(MediaItem.fromUri(Uri.parse(loc)),pos);
            p.setPlaybackSpeed(SPEEDS[speed]);p.prepare();p.setPlayWhenReady(!paused);
        }catch(RuntimeException|LinkageError e){
            android.util.Log.w("CourseTV","Player "+e.getClass().getSimpleName());
            fail("当前设备无法播放，按确定重试");
        }
    }
    private void save(){
        if(progressId==null||(!firstFrame&&!ended))return;
        long progress=ended?0:pos;
        prefs.edit().putLong(progressId,progress).putLong("at."+progressId,System.currentTimeMillis()).apply();
    }
    private void release(){
        if(player!=null){
            if(firstFrame)pos=player.getCurrentPosition();
            save();ExoPlayer p=player;player=null;p.release();
        }
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }
    private final Runnable tick=new Runnable(){
        public void run(){
            if(!foreground)return;
            if(player!=null&&firstFrame&&!ended){
                pos=player.getCurrentPosition();
                if(Math.abs(pos-lastSave)>10000){lastSave=pos;save();}
            }
            if(lesson!=null&&zone!=READING&&tab<3){
                int i=lesson.at(tab,pos);
                cursor[tab]=Math.max(0,i);scroll[tab]=0;
            }
            board.invalidate();main.postDelayed(this,220);
        }
    };
    @Override protected void onResume(){
        super.onResume();foreground=true;Board.immersive(this);startVideo();main.post(tick);
    }
    @Override protected void onPause(){
        foreground=false;main.removeCallbacks(tick);release();super.onPause();
    }
    @Override protected void onDestroy(){++nonce;release();main.removeCallbacksAndMessages(null);super.onDestroy();}
    @Override protected void onSaveInstanceState(Bundle b){super.onSaveInstanceState(b);b.putLong("position",pos);b.putBoolean("paused",paused);}

    private void seek(long target){
        pos=Math.max(0,duration>0?Math.min(duration-1,target):target);
        if(player!=null){ended=false;player.seekTo(pos);}
    }
    private void toggle(){
        if(lesson==null){load();return;}
        if(!error.isEmpty()){release();paused=false;startVideo();return;}
        if(player==null)return;
        if(ended){seek(0);player.play();}
        else if(player.getPlayWhenReady())player.pause();
        else player.play();
        paused=!player.getPlayWhenReady();save();
    }
    private void full(boolean enabled){
        full=enabled;zone=PLAYER;resize();board.invalidate();
    }
    private void subtitles(){
        mode=lesson!=null&&lesson.bilingual?(mode+1)%4:mode==3?1:3;
        SharedPreferences.Editor editor=prefs.edit().putBoolean("show",mode!=3);
        if(lesson!=null&&lesson.bilingual&&mode!=3)editor.putInt("subtitles",mode);
        editor.apply();
    }
    private void command(){
        switch(control){
            case 0:full(true);break;
            case 1:speed=(speed+1)%SPEEDS.length;if(player!=null)player.setPlaybackSpeed(SPEEDS[speed]);
                prefs.edit().putInt("speed",speed).apply();break;
            case 2:subtitles();break;
            case 3:zone=TABS_ZONE;break;
        }
    }
    private void move(int dir){
        List<Line> page=lesson.pages.get(tab);
        if(page.isEmpty())return;
        int i=cursor[tab];
        int max=board.maxScroll();
        if(dir>0&&scroll[tab]<max){scroll[tab]=Math.min(max,scroll[tab]+300);return;}
        if(dir<0&&scroll[tab]>0){scroll[tab]=Math.max(0,scroll[tab]-300);return;}
        if(dir<0&&i==0){zone=TABS_ZONE;return;}
        cursor[tab]=Board.clamp(i+dir,page.size()-1);scroll[tab]=0;
    }
    @Override public boolean onKeyDown(int k,KeyEvent e){
        boolean ok=Board.ok(k);
        if(e.getRepeatCount()>0&&(ok||k==KEYCODE_BACK||k==KEYCODE_MENU))return true;
        lastControl=SystemClock.uptimeMillis();
        if(k==KEYCODE_BACK){
            if(full)full(false);else if(zone!=PLAYER)zone=PLAYER;
            else{finish();return true;}
        }else if(k==KEYCODE_MEDIA_PLAY_PAUSE)toggle();
        else if(k==KEYCODE_MEDIA_PLAY||k==KEYCODE_MEDIA_PAUSE){
            paused=k==KEYCODE_MEDIA_PAUSE;if(player!=null)player.setPlayWhenReady(!paused);
        }else if(k==KEYCODE_MEDIA_FAST_FORWARD||k==KEYCODE_MEDIA_REWIND)seek(pos+(k==KEYCODE_MEDIA_FAST_FORWARD?10000:-10000));
        else if(k==KEYCODE_CAPTIONS)subtitles();
        else if(k==KEYCODE_MENU)full(!full);
        else if(zone==PLAYER){
            if(ok)toggle();
            else if(k==KEYCODE_DPAD_LEFT||k==KEYCODE_DPAD_RIGHT)
                seek(pos+(k==KEYCODE_DPAD_LEFT?-1:1)*(e.getRepeatCount()>5?30000:10000));
            else if(k==KEYCODE_DPAD_DOWN){if(full)full(false);zone=COMMAND;control=0;}
            else if(k==KEYCODE_DPAD_UP){if(full)full(false);else zone=TABS_ZONE;}
            else return super.onKeyDown(k,e);
        }else if(zone==COMMAND){
            if(ok)command();
            else if(k==KEYCODE_DPAD_UP)zone=PLAYER;
            else if(k==KEYCODE_DPAD_DOWN)zone=TABS_ZONE;
            else if(k==KEYCODE_DPAD_RIGHT){if(control==3)zone=TABS_ZONE;else control++;}
            else if(k==KEYCODE_DPAD_LEFT){if(control==0)zone=PLAYER;else control--;}
            else return super.onKeyDown(k,e);
        }else if(zone==TABS_ZONE){
            if(k==KEYCODE_DPAD_LEFT||k==KEYCODE_DPAD_RIGHT){
                int step=k==KEYCODE_DPAD_LEFT?-1:1;
                if(tab==0&&step<0)zone=PLAYER;
                else tab=(tab+step+TABS.length)%TABS.length;
                if(lesson!=null&&tab<3){cursor[tab]=Math.max(0,lesson.at(tab,pos));scroll[tab]=0;}
            }else if(ok||k==KEYCODE_DPAD_DOWN){
                if(lesson!=null&&!lesson.pages.get(tab).isEmpty())zone=READING;
            }else if(k==KEYCODE_DPAD_UP)zone=PLAYER;
            else return super.onKeyDown(k,e);
        }else if(lesson!=null){
            if(k==KEYCODE_DPAD_LEFT)zone=PLAYER;
            else if(k==KEYCODE_DPAD_RIGHT)zone=TABS_ZONE;
            else if(k==KEYCODE_DPAD_UP||k==KEYCODE_DPAD_DOWN)move(k==KEYCODE_DPAD_UP?-1:1);
            else if(k==KEYCODE_PAGE_UP||k==KEYCODE_PAGE_DOWN){
                cursor[tab]=Board.clamp(cursor[tab]+(k==KEYCODE_PAGE_UP?-5:5),lesson.pages.get(tab).size()-1);scroll[tab]=0;
            }else if(ok){
                Line line=lesson.pages.get(tab).get(cursor[tab]);
                if(line.start>=0){seek(line.start);if(player!=null&&error.isEmpty()){player.play();paused=false;}zone=PLAYER;}
                else move(1);
            }else return super.onKeyDown(k,e);
        }
        board.invalidate();return true;
    }

    private final class StudyBoard extends Board {
        private int overflow;
        StudyBoard(){super(StudyActivity.this);}
        int maxScroll(){return overflow;}
        // Split prose on actual line endings, including long CJK paragraphs.
        // Moving down never hides the first half of a line behind the tab bar.
        void paginate(Lesson item){
            for(int t=3;t<=4;t++){
                List<Line> chunks=new ArrayList<>();
                for(Line l:item.pages.get(t)){
                    if(height(l,true)<=499){chunks.add(l);continue;}
                    StaticLayout text=layout(l.body,357,18,SOFT,10000,false);
                    if(text.getLineCount()==0||l.body.isEmpty()){chunks.add(l);continue;}
                    for(int i=0;i<text.getLineCount();i+=14){
                        int end=Math.min(i+14,text.getLineCount());
                        String body=l.body.substring(text.getLineStart(i),text.getLineEnd(end-1));
                        chunks.add(new Line(-1,-1,i==0?l.title:"",body,0));
                    }
                }
                item.pages.set(t,chunks);
            }
        }
        @Override void paint(){
            boolean playing=player!=null&&player.isPlaying();
            boolean showControls=SystemClock.uptimeMillis()-lastControl<2600||!playing;
            if(!full){
                g.save();g.clipOutRect(40,85,782,502);background();g.restore();
                mark(39,25,38);
                label(album,92,35,682,15,AQUA);
                strong(title,92,63,679,22,PAPER);
                if(zone==PLAYER)edge(38,83,784,504,7,AQUA);
            }
            if(!firstFrame||ended||!error.isEmpty()){
                String hint=error.isEmpty()?message:error;
                if(!hint.isEmpty()){
                    if(full)rect(185,320,1095,410,12,0xd8101f2f);
                    center(hint,full?185:62,full?367:298,full?910:695,20,error.isEmpty()?PAPER:WARN);
                }
            }else if(!message.isEmpty()){
                rect(full?44:60,full?43:100,full?199:215,full?83:140,8,0xcc0b1422);
                label(message,full?60:76,full?70:127,132,17,PAPER);
            }
            String caption=lesson==null?"":lesson.subtitle(mode,pos);
            if(!caption.isEmpty()){
                int width=full?1090:708,size=full?29:21;
                android.text.TextPaint p=new android.text.TextPaint(Paint.ANTI_ALIAS_FLAG);
                p.setTypeface(BOLD);p.setTextSize(size);p.setColor(Color.WHITE);
                p.setShadowLayer(3,0,1,Color.BLACK);
                StaticLayout l=StaticLayout.Builder.obtain(caption,0,caption.length(),p,width)
                    .setAlignment(android.text.Layout.Alignment.ALIGN_CENTER).setLineSpacing(3,1).setMaxLines(4)
                    .setIncludePad(false).setEllipsize(android.text.TextUtils.TruncateAt.END).build();
                float bottom=full?(showControls?576:667):483;
                float x=full?95:57;
                rect(x-3,bottom-l.getHeight()-8,x+width+3,bottom+8,9,0xb0000711);
                draw(l,x,bottom-l.getHeight());
            }
            float f=duration>0?(float)pos/duration:0;
            if(full){
                if(showControls){
                    rect(34,600,1246,692,15,0xd5081421);
                    strong(title,57,635,870,21,PAPER);
                    label(clock(pos)+"  /  "+clock(duration),1005,635,215,19,PAPER);
                    track(57,661,1164,f,AQUA);
                }
            }else{
                track(40,526,742,f,AQUA);
                dot(40+742*Math.max(0,Math.min(f,1)),528,6,AQUA);
                label((playing?"播放中":ended?"已结束":paused?"已暂停":"进度")+"   "+clock(pos)+"  /  "+clock(duration),40,563,303,18,PAPER);
                String now="";
                if(lesson!=null){
                    int i=lesson.at(1,pos);
                    if(i>=0)now=lesson.pages.get(1).get(i).title;
                }
                label(now,360,563,421,17,SOFT);
                button("全屏",40,591,122,zone==COMMAND&&control==0,false);
                button("倍速  "+SPEED_LABELS[speed],174,591,155,zone==COMMAND&&control==1,speed!=0);
                button("字幕  "+MODES[mode],341,591,168,zone==COMMAND&&control==2,false);
                button("学习资料  →",521,591,169,zone==COMMAND&&control==3,zone>=TABS_ZONE);
                String tip=zone==PLAYER?"确定  播放 / 暂停      ← →  10 秒      ↑  资料      ↓  控制      返回  课程库":
                    zone==COMMAND?"← →  选择操作      确定  切换      ↑  回到视频":
                    zone==TABS_ZONE?"← →  切换资料      ↓  阅读内容      返回  回到视频":
                    "↑ ↓  浏览      "+(tab<3?"确定  跳至该处":"确定  下一段")+"      ←  回到视频      →  切换资料";
                label(tip,41,683,745,17,SOFT);
                readPanel();
            }
            describe((full?"全屏":TABS[tab])+" "+(zone==READING?"阅读":zone==TABS_ZONE?"栏目":zone==COMMAND?"控制":"视频")
                +" "+(error.isEmpty()?playing?"播放中":ended?"已结束":paused?"已暂停":"准备中":error)
                +" "+clock(pos)+" "+(firstFrame?"画面已解码":"")+" "+(cursor[tab]+1));
        }

        void readPanel(){
            rect(808,25,1241,692,21,PANEL);
            int[] start={822,899,994,1072,1150};
            int[] widths={72,90,73,73,76};
            for(int j=0;j<TABS.length;j++){
                if(tab==j)button(TABS[j],start[j],42,widths[j],zone==TABS_ZONE,true);
                else center(TABS[j],start[j],70,widths[j],17,SOFT);
            }
            rule(828,102,1221);
            if(lesson==null||lesson.pages.get(tab).isEmpty()){
                center(lesson==null?(error.isEmpty()?"正在读取…":"暂无资料"):"这门课暂无"+TABS[tab],822,346,404,20,SOFT);
                return;
            }
            List<Line> lines=lesson.pages.get(tab);
            int cursorIndex=clamp(cursor[tab],lines.size()-1);
            Line line=lines.get(cursorIndex);
            float focusH=height(line,true);
            overflow=Math.max(0,(int)Math.ceil(focusH-512));
            float y=tab>=3||cursorIndex==0?119:Math.max(118,Math.min(259,629-focusH));
            y-=scroll[tab];
            g.save();g.clipRect(818,113,1231,639);
            float prev=y;
            for(int i=cursorIndex-1;i>=0&&prev>113;i--){
                Line other=lines.get(i);prev-=height(other,false)+6;
                section(other,prev,false,i);
            }
            section(line,y,true,cursorIndex);
            y+=focusH+6;
            for(int i=cursorIndex+1;i<lines.size()&&y<639;i++){
                Line other=lines.get(i);
                section(other,y,false,i);y+=height(other,false)+6;
            }
            g.restore();
            rule(828,649,1221);
            String follow=overflow>scroll[tab]?"↓  继续阅读":zone==READING?"自由阅读":tab<3?"跟随播放":"按 ↓ 阅读";
            label(follow,837,678,230,16,AQUA);
            label((cursorIndex+1)+" / "+lines.size(),1095,678,125,16,SOFT);
        }
        int height(Line l,boolean active){
            int w=357-l.depth*10;
            int sum=l.start>=0?45:18;
            if(!l.title.isEmpty())sum+=layout(l.title,w,19,PAPER,active?1000:3,true).getHeight()+6;
            if(!l.body.isEmpty())sum+=layout(l.body,w,18,SOFT,active?1500:3,false).getHeight()+4;
            return sum+14;
        }
        void section(Line line,float y,boolean active,int index){
            int w=357-line.depth*10;float x=848+line.depth*10;
            boolean chosen=active&&zone==READING;
            boolean current=tab<3&&lesson.at(tab,pos)==index;
            int bg=chosen?PAPER:current||active?0xff1b3e50:PANEL;
            int h=height(line,active);
            if(bg!=PANEL)rect(824,y,1225,y+h,12,bg);
            if(current)rect(825,y+14,829,y+h-14,2,chosen?0xff126b6b:AQUA);
            y+=13;
            if(line.start>=0){
                text(clock(line.start),x,y+16,126,15,chosen?0xff206664:current?AQUA:BLUE,NUM);
                if(current)label("当前",x+116,y+16,88,14,chosen?0xff206664:AQUA);
                y+=28;
            }
            if(!line.title.isEmpty())y+=paragraph(line.title,x,y,w,19,chosen?NIGHT:active?PAPER:0xffc7d6e4,active?1000:3,true)+6;
            if(!line.body.isEmpty())paragraph(line.body,x,y,w,18,chosen?PANEL:tab==0&&active?AQUA:tab>=3&&active?PAPER:SOFT,active?1500:3,false);
        }
    }
}
