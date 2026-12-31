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
import static dev.liuqi.coursenavigator.tv.Courses.*;
import static android.view.KeyEvent.*;

public final class StudyActivity extends Activity {
    static final int PLAYER=0, COMMAND=1, TABS_ZONE=2, READING=3, SEEK=4;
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
    private boolean firstFrame,paused,full,ended,foreground,loading,textOnly,tabChanged;
    private int zone=PLAYER,keyOrigin=PLAYER,control,speed,mode,nonce;
    private ReadingPane reader;
    private static final int LAST_CONTROL=3;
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
        board=new StudyBoard();reader=new ReadingPane(board);
        reader.size(prefs.getBoolean("largeReader",false));
        root.addView(board,new FrameLayout.LayoutParams(-1,-1));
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
                        reader.select(loaded.initialTab(prefs.getInt("materialTab",-1)));
                        reader.language(TranscriptMode.load(prefs.getInt("transcriptMode",0),loaded.bilingual));
                        progressId=Vault.keyOf(source.address+"/"+id);
                        if(pos==0)pos=prefs.getLong(progressId,0);
                        if(duration>0&&pos>=duration-2000)pos=0;
                        mode=loaded.bilingual?Board.clamp(prefs.getInt("subtitles",0),3):1;
                        if(!prefs.getBoolean("show",true))mode=3;
                        message="";
                        textOnly=loaded.movie.isEmpty()&&loaded.direct.isEmpty();
                        if(textOnly){
                            full=false;zone=TABS_ZONE;reader.textOnly();
                            video.setVisibility(View.GONE);
                        }else if(foreground)startVideo();
                        reader.sync(lesson,pos,duration,canFollow());board.invalidate();
                    });
                }
            }catch(Exception|LinkageError e){
                main.post(()->{if(serial==nonce){loading=false;fail("课程资料读取失败，按确定重试");}});
            }
        },"lesson").start();
    }
    private void resize(){
        if(board==null||board.getWidth()<1)return;
        float w=full?board.getWidth():reader.videoWidth()*board.scale;
        float h=full?board.getHeight():reader.videoHeight()*board.scale;
        float cx=full?w/2:board.x0+ReadingPane.LEFT*board.scale+w/2;
        float cy=full?h/2:board.y0+ReadingPane.TOP*board.scale+h/2;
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
        if(lesson==null||player!=null||textOnly)return;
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
            if(!full)reader.sync(lesson,pos,duration,canFollow());
            board.invalidate();main.postDelayed(this,220);
        }
    };
    @Override protected void onResume(){
        super.onResume();foreground=true;Board.immersive(this);startVideo();main.post(tick);
    }
    @Override protected void onPause(){
        foreground=false;main.removeCallbacks(tick);rememberTab();release();super.onPause();
    }
    @Override protected void onDestroy(){++nonce;release();main.removeCallbacksAndMessages(null);super.onDestroy();}
    @Override protected void onSaveInstanceState(Bundle b){super.onSaveInstanceState(b);b.putLong("position",pos);b.putBoolean("paused",paused);}

    private void seek(long target){
        seek(target,false);
    }
    private void seek(long target,boolean fromReader){
        pos=Math.max(0,duration>0?Math.min(duration-1,target):target);
        // Preserve the exact row (and page) chosen by the viewer through asynchronous seeks.
        if(fromReader)reader.hold();else reader.resume();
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
    private boolean canFollow(){
        return player!=null&&error.isEmpty();
    }
    private void rememberTab(){
        if(tabChanged&&!reader.empty(lesson)){
            prefs.edit().putInt("materialTab",reader.tab()).apply();
            tabChanged=false;
        }
    }
    private void returnToVideo(){
        if(zone==TABS_ZONE||zone==READING)rememberTab();
        zone=textOnly?TABS_ZONE:PLAYER;
    }
    private void full(boolean enabled){
        full=enabled;reader.resume();returnToVideo();resize();board.invalidate();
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
            case 3:
                reader.resize(!reader.large(),lesson);
                prefs.edit().putBoolean("largeReader",reader.large()).apply();
                resize();break;
        }
    }
    private void openReader(){
        if(reader.empty(lesson))zone=TABS_ZONE;
        else{rememberTab();zone=READING;}
    }
    private void seekStep(int k,KeyEvent e){
        seek(pos+(k==KEYCODE_DPAD_LEFT?-1:1)*(e.getRepeatCount()>5?30000:10000));
    }
    private boolean splitKey(int k,boolean ok,KeyEvent e){
        boolean left=k==KEYCODE_DPAD_LEFT,right=k==KEYCODE_DPAD_RIGHT;
        boolean up=k==KEYCODE_DPAD_UP,down=k==KEYCODE_DPAD_DOWN;
        // A held arrow must never turn into a different action on the next control.
        if(e.getRepeatCount()>0&&zone!=keyOrigin)return true;
        if(zone==PLAYER){
            if(ok)toggle();
            else if(left||right){
                if(full)seekStep(k,e);
                else if(right)openReader();
            }else if(down){if(full)full(false);zone=SEEK;}
            else if(up){if(full)full(false);else zone=TABS_ZONE;}
            else return false;
        }else if(zone==SEEK){
            if(left||right)seekStep(k,e);
            else if(up||ok)zone=PLAYER;
            else if(down){zone=COMMAND;control=0;}
            else return false;
        }else if(zone==COMMAND){
            if(ok)command();
            else if(up)zone=SEEK;
            else if(left||right)control=Board.clamp(control+(right?1:-1),LAST_CONTROL);
            else if(!down)return false;
        }else if(zone==TABS_ZONE){
            if(left||right){
                int next=Board.clamp(reader.tab()+(right?1:-1),TABS.length-1);
                if(next!=reader.tab()){reader.select(next);tabChanged=lesson!=null;}
            }else if(ok||down)openReader();
            else if(up&&!textOnly)returnToVideo();
            else if(!up)return false;
        }else if(!reader.empty(lesson)){
            if(left)returnToVideo();
            else if(right){
                if(e.getRepeatCount()==0&&reader.tab()==CAPTIONS&&lesson.bilingual){
                    reader.language(reader.language().next());
                    prefs.edit().putInt("transcriptMode",reader.language().ordinal()).apply();
                }
            }
            else if(up||down){
                if(!reader.move(lesson,up?-1:1)&&e.getRepeatCount()==0)zone=TABS_ZONE;
            }else if(k==KEYCODE_PAGE_UP||k==KEYCODE_PAGE_DOWN){
                reader.skip(lesson,k==KEYCODE_PAGE_UP?-5:5);
            }else if(ok){
                Line line=reader.selected(lesson);
                if(line.start>=0&&canFollow()){
                    seek(line.start,true);player.play();paused=false;
                }else reader.move(lesson,1);
            }else return false;
        }
        return true;
    }
    @Override public boolean onKeyDown(int k,KeyEvent e){
        if(e.getRepeatCount()==0)keyOrigin=zone;
        boolean ok=Board.ok(k);
        if(e.getRepeatCount()>0&&(ok||k==KEYCODE_BACK||k==KEYCODE_MENU))return true;
        lastControl=SystemClock.uptimeMillis();
        if(textOnly&&(k==KEYCODE_MENU||k==KEYCODE_CAPTIONS||k==KEYCODE_MEDIA_PLAY_PAUSE
                ||k==KEYCODE_MEDIA_PLAY||k==KEYCODE_MEDIA_PAUSE
                ||k==KEYCODE_MEDIA_FAST_FORWARD||k==KEYCODE_MEDIA_REWIND))return true;
        if(k==KEYCODE_BACK){
            if(textOnly&&zone==TABS_ZONE){finish();return true;}
            if(full)full(false);
            else if(zone==READING&&reader.held()&&canFollow()&&lesson.timed(reader.tab()))reader.resume();
            else if(zone!=PLAYER)returnToVideo();
            else{finish();return true;}
        }else if(k==KEYCODE_MEDIA_PLAY_PAUSE)toggle();
        else if(k==KEYCODE_MEDIA_PLAY||k==KEYCODE_MEDIA_PAUSE){
            paused=k==KEYCODE_MEDIA_PAUSE;
            if(player!=null){if(!paused&&ended)seek(0);player.setPlayWhenReady(!paused);save();}
        }else if(k==KEYCODE_MEDIA_FAST_FORWARD||k==KEYCODE_MEDIA_REWIND)seek(pos+(k==KEYCODE_MEDIA_FAST_FORWARD?10000:-10000));
        else if(k==KEYCODE_CAPTIONS)subtitles();
        else if(k==KEYCODE_MENU)full(!full);
        else if(!splitKey(k,ok,e))return super.onKeyDown(k,e);
        reader.sync(lesson,pos,duration,canFollow());
        board.invalidate();return true;
    }

    private final class StudyBoard extends Board {
        private String lastCaption;
        private int lastCaptionWidth;
        private TextPages primary,translation;
        private int captionIndex,captionCount;
        StudyBoard(){super(StudyActivity.this);}

        private StaticLayout captionLines(String text,int width,int size){
            android.text.TextPaint p=new android.text.TextPaint(Paint.ANTI_ALIAS_FLAG|Paint.SUBPIXEL_TEXT_FLAG);
            p.setTypeface(full?BOLD:NORMAL);
            if(full)p.setShadowLayer(3,0,1,Color.BLACK);
            p.setColor(Color.WHITE);p.setTextSize(size);
            return StaticLayout.Builder.obtain(text,0,text.length(),p,width)
                .setAlignment(android.text.Layout.Alignment.ALIGN_CENTER).setLineSpacing(3,1)
                .setIncludePad(false).setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE).build();
        }
        // Allocate whole lines to both languages. Advance both tracks together inside
        // the cue, including the last page. Full text is also reachable under 字幕.
        private void captions(boolean showControls){
            captionCount=captionIndex=0;
            if(lesson==null||mode==3)return;
            int i=lesson.at(CAPTIONS,pos);
            if(i<0)return;
            Line cue=lesson.pages.get(CAPTIONS).get(i);
            if(pos>=cue.end)return;
            String caption=cue.caption(mode);
            if(caption.isEmpty())return;
            int width=full?1090:reader.videoWidth()-12;
            int imageBottom=ReadingPane.TOP+reader.videoHeight();
            int room=full?200:542-imageBottom-10;
            if(!caption.equals(lastCaption)||width!=lastCaptionWidth||lastMode!=mode){
                lastCaption=caption;lastCaptionWidth=width;lastMode=mode;
                boolean both=mode==0&&!cue.body.isEmpty()&&!cue.title.isEmpty()&&!cue.title.equals(cue.body);
                int size=full?29:reader.large()?22:21;
                StaticLayout a,b;
                for(;;size--){
                    a=captionLines(both?cue.title:caption,width,size);
                    b=both?captionLines(cue.body,width,size):null;
                    if(size<=(full?25:18)||a.getHeight()+(both?b.getHeight()+3:0)<=room)break;
                }
                int split=room;
                if(b!=null){
                    int available=room-3;
                    int wanted=Math.round((float)available*a.getHeight()/(a.getHeight()+b.getHeight()));
                    int min=a.getLineBottom(0),max=available-b.getLineBottom(0);
                    split=a.getHeight()+b.getHeight()<=available?a.getHeight():Math.max(min,Math.min(max,wanted));
                    // Reuse the fraction of a line left over by one language for the other.
                    int n=a.getLineCount();
                    int line=a.getLineForVertical(split);
                    if(line>0&&line<n&&a.getLineBottom(line)>split)split=a.getLineBottom(line-1);
                }
                primary=new TextPages(a,split);
                translation=b==null?null:new TextPages(b,room-3-split);
            }
            captionCount=Math.max(primary.count(),translation==null?0:translation.count());
            captionIndex=Board.clamp((int)((pos-cue.start)*(double)captionCount/(cue.end-cue.start)),captionCount-1);
            int first=primary.trackPage(captionIndex,captionCount);
            int second=translation==null?0:translation.trackPage(captionIndex,captionCount);
            int height=primary.height(first)+(translation==null?0:3+translation.height(second));
            int x=full?95:ReadingPane.LEFT+6;
            float y=full?(showControls?576:667)-height:imageBottom+8+(room-height)/2f;
            if(full)rect(x-3,y-8,x+width+3,y+height+8,9,0xb0000711);
            primary.draw(this,first,x,y);
            if(translation!=null)translation.draw(this,second,x,y+primary.height(first)+3);
        }
        private int lastMode=-1;

        private void controls(boolean playing,float fraction){
            int left=ReadingPane.LEFT,w=reader.videoWidth();
            if(zone==SEEK)rect(left-7,539,left+w+7,566,9,0xff255967);
            track(left,551,w,fraction,AQUA);
            dot(left+w*Math.max(0,Math.min(fraction,1)),553,zone==SEEK?9:6,zone==SEEK?PAPER:AQUA);
            String status=ended?"已结束":playing?"播放中":paused?"已暂停":"进度";
            String time=status+"   "+clock(pos)+"  /  "+clock(duration);
            pen.setTextSize(18);pen.setTypeface(NORMAL);
            int used=(int)Math.ceil(pen.measureText(time))+16;
            label(time,left,588,used,18,PAPER);
            int now=lesson==null?-1:lesson.at(TIMELINE,pos);
            if(zone==SEEK)label("←  10 秒  →",left+used,588,w-used,18,AQUA);
            else if(captionCount>1)label("字幕   "+(captionIndex+1)+" / "+captionCount,left+used,588,w-used,17,AQUA);
            else if(now>=0)wrap(lesson.pages.get(TIMELINE).get(now).title,left+used,562,w-used,42,17,14,SOFT,false);
            String[] labels={"全屏","倍速 "+SPEED_LABELS[speed],"画面字幕 "+MODES[mode],reader.large()?"标准分屏":"放大资料"};
            int[] sizes=reader.large()?new int[]{68,111,142,109}:new int[]{103,139,180,140};
            int x=left;
            for(int i=0;i<labels.length;i++){
                button(labels[i],x,607,sizes[i],zone==COMMAND&&control==i,
                    (i==1&&speed!=0)||(i==3&&reader.large()));
                x+=sizes[i]+(reader.large()?6:10);
            }
            String tip;
            if(zone==PLAYER)tip="确定 暂停 / 播放    → 阅读    ↑ 栏目    ↓ 进度";
            else if(zone==SEEK)tip="← → 调进度     ↓ 播放控制     确定 回视频";
            else if(zone==COMMAND)tip="← → 选择    确定 切换    ↑ 进度    返回 视频";
            else if(zone==TABS_ZONE)tip="← → 切换资料    ↓ 阅读    返回 回视频";
            else{
                boolean jump=canFollow()&&!reader.empty(lesson)&&reader.selected(lesson).start>=0;
                if(reader.tab()==CAPTIONS&&jump)
                    tip="↑ ↓ 选句    确定 播放    ← 视频"+(lesson.bilingual?"    → 切语言":"");
                else tip="↑ ↓ 翻阅    确定 "+(jump?"从此段播放":"继续阅读")+"    ← 回视频";
            }
            wrap(tip,left,653,w,46,17,16,SOFT,false);
        }

        private void materialOnly(){
            background();
            mark(36,33,44);label("仅学习资料",94,63,250,21,AQUA);
            label(album,36,148,299,19,SOFT);
            int height=paragraph(title,36,168,299,29,PAPER,4,true);
            if(!lesson.summary.isEmpty())paragraph(lesson.summary,36,199+height,299,20,SOFT,7,false);
            rule(36,559,329);
            if(zone==TABS_ZONE){
                label("← →  切换资料",36,602,300,20,PAPER);
                label("↓  阅读正文",36,639,300,20,PAPER);
                label("返回  课程库",36,679,300,19,SOFT);
            }else{
                label(reader.tab()==CAPTIONS&&lesson.bilingual?"↑ ↓ 翻阅    → 切语言":"↑ ↓  翻阅",36,602,300,20,PAPER);
                label("确定  继续阅读",36,639,300,20,PAPER);
                label("返回  资料栏目",36,679,300,19,SOFT);
            }
            reader.paint(lesson,zone==TABS_ZONE,zone==READING,false,false,pos);
            describe(TABS[reader.tab()]+" "+(zone==READING?"阅读":"栏目")+" 仅资料 "+(reader.index()+1)+" 第"+(reader.page()+1)+"页");
        }

        @Override void paint(){
            if(textOnly){materialOnly();return;}
            boolean playing=player!=null&&player.isPlaying();
            boolean showControls=SystemClock.uptimeMillis()-lastControl<2600||!playing;
            int x=ReadingPane.LEFT,y=ReadingPane.TOP,w=reader.videoWidth(),h=reader.videoHeight();
            if(!full){
                g.save();g.clipOutRect(x,y,x+w,y+h);background();g.restore();
                mark(x,26,41);
                if(layout(title,w-56,23,PAPER,4,true).getLineCount()==1){
                    label(album,x+55,37,w-56,16,AQUA);
                    strong(title,x+55,65,w-56,23,PAPER);
                }else wrap(title,x+55,12,w-56,67,22,16,PAPER,true);
                if(zone==PLAYER)edge(x-2,y-2,x+w+2,y+h+2,6,AQUA);
            }
            if(!firstFrame||ended||!error.isEmpty()){
                String hint=error.isEmpty()?message:error;
                if(!hint.isEmpty()){
                    if(full)rect(185,320,1095,410,12,0xd8101f2f);
                    center(hint,full?185:x+12,full?367:y+h/2f+7,full?910:w-24,20,error.isEmpty()?PAPER:WARN);
                }
            }else if(!message.isEmpty()){
                rect(full?44:x+14,full?43:y+14,full?199:x+169,full?83:y+54,8,0xcc0b1422);
                label(message,full?60:x+30,full?70:y+41,132,17,PAPER);
            }
            captions(showControls);
            float fraction=duration>0?(float)pos/duration:0;
            if(full){
                if(showControls){
                    rect(34,600,1246,692,15,0xd5081421);
                    wrap(title,57,603,870,55,21,17,PAPER,true);
                    label(clock(pos)+"  /  "+clock(duration),1005,635,215,19,PAPER);
                    track(57,661,1164,fraction,AQUA);
                }
            }else{
                controls(playing,fraction);
                reader.paint(lesson,zone==TABS_ZONE,zone==READING,canFollow(),loading,pos);
            }
            describe((full?"全屏":TABS[reader.tab()])+" "+(zone==READING?"阅读":zone==TABS_ZONE?"栏目":zone==COMMAND?"控制 "+(control+1):zone==SEEK?"进度":"视频")
                +" "+(error.isEmpty()?playing?"播放中":ended?"已结束":paused?"已暂停":"准备中":error)
                +" "+clock(pos)+" "+(firstFrame?"画面已解码":"")+" "+(reader.index()+1)+" 第"+(reader.page()+1)+"页"
                +(reader.held()?" 手动阅读":"")+(captionCount>1?" 字幕"+(captionIndex+1)+"/"+captionCount:"")
                +(reader.tab()==CAPTIONS?" 右栏"+reader.language().label:"")+" 画面字幕"+MODES[mode]);
        }
    }
}
