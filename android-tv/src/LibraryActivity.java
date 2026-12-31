package dev.liuqi.coursenavigator.tv;

import android.app.*;
import android.content.*;
import android.os.*;
import android.text.InputType;
import android.view.*;
import android.widget.*;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;
import static dev.liuqi.coursenavigator.tv.Courses.*;
import static android.view.KeyEvent.*;

public final class LibraryActivity extends Activity {
    private final ExecutorService io=Executors.newFixedThreadPool(2);
    private final Handler main=new Handler(Looper.getMainLooper());
    private final List<Course> all=new ArrayList<>();
    private final ArrayList<List<Course>> albums=new ArrayList<>();
    private final List<String> names=new ArrayList<>(),groups=new ArrayList<>();
    private LibrarySource source;
    private Shelf screen;
    private SharedPreferences prefs;
    private Vault vault;
    private Pairing pairing;
    private AlertDialog dialog;
    private int album,index,zone=LIST,tool,returnZone=LIST,detailPage;
    private final Map<String,String> selectedIds=new HashMap<>();
    private volatile int request;
    private boolean loading;
    private String status="",notice="";
    private Lesson preview;
    private Runnable pending;
    private static final int SIDEBAR=0, LIST=1, TOOLS=2, DETAILS=3;

    @Override protected void onCreate(Bundle b){
        super.onCreate(b);
        Board.immersive(this);
        prefs=getSharedPreferences("watch",MODE_PRIVATE);
        vault=new Vault(this);
        screen=new Shelf();setContentView(screen);screen.requestFocus();
        try{source=vault.current();}catch(Exception ex){status="本机保存的连接不可用，请重新连接。";}
        if(source!=null)load(source,false);
        else{zone=TOOLS;tool=1;}
    }
    @Override protected void onResume(){
        super.onResume();Board.immersive(this);
        if(!all.isEmpty()){
            String id=selected().id;
            rebuild(id);
            screen.invalidate();
        }
    }
    @Override protected void onDestroy(){
        ++request;main.removeCallbacksAndMessages(null);
        if(pairing!=null)pairing.close();
        if(dialog!=null)dialog.dismiss();
        io.shutdownNow();super.onDestroy();
    }
    private List<Course> rows(){return albums.get(album);}
    private Course selected(){return all.isEmpty()?null:rows().get(index);}
    private long position(Course c){return prefs.getLong(Vault.keyOf(source.address+"/"+c.id),0);}
    private void rebuild(String prefer){
        String current=album<names.size()?names.get(album):"";
        albums.clear();names.clear();groups.clear();
        if(all.isEmpty())return;
        ArrayList<Course> recent=new ArrayList<>();
        Map<String,List<Course>> grouped=new LinkedHashMap<>();
        for(Course c:all){
            if(position(c)>0)recent.add(c);
            grouped.computeIfAbsent(c.album,k->new ArrayList<>()).add(c);
        }
        recent.sort((a,b)->Long.compare(prefs.getLong("at."+Vault.keyOf(source.address+"/"+b.id),0),
            prefs.getLong("at."+Vault.keyOf(source.address+"/"+a.id),0)));
        names.add("全部课程");groups.add("");albums.add(all);
        if(!recent.isEmpty()){names.add("继续学习");groups.add("");albums.add(recent);}
        for(Map.Entry<String,List<Course>> g:grouped.entrySet()){
            names.add(g.getKey());groups.add(g.getValue().get(0).group);albums.add(g.getValue());
        }
        album=Math.max(0,names.indexOf(current));index=0;
        if(prefer!=null)for(int i=0;i<rows().size();i++)if(rows().get(i).id.equals(prefer)){index=i;break;}
    }
    private void load(LibrarySource next,boolean remember){
        loading=true;status="正在读取课程库…";notice="";screen.invalidate();
        int serial=++request;
        String last=selected()==null?null:selected().id;
        io.execute(()->{
            try(SmbLibrary s=new SmbLibrary(next)){
                List<Course> data=parse(s.json("catalog.json"));
                if(remember&&serial==request)vault.save(next);
                main.post(()->{
                    if(serial!=request||isFinishing())return;
                    boolean changed=source==null||!source.address.equals(next.address);
                    source=next;
                    all.clear();all.addAll(data);
                    if(changed){names.clear();selectedIds.clear();album=index=0;}
                    rebuild(changed?null:last);
                    loading=false;zone=all.isEmpty()?TOOLS:LIST;
                    status=all.isEmpty()?"中心库还没有课程，请在电脑端选择同步。":"";
                    focus();
                });
            }catch(Exception|LinkageError e){
                String type=e.getClass().getSimpleName();
                if(e instanceof com.hierynomus.mssmb2.SMBApiException)
                    type+=" "+((com.hierynomus.mssmb2.SMBApiException)e).getStatus();
                android.util.Log.w("CourseTV","Library "+type);
                String message=type.contains("LOGON")?"登录失败，请检查账号和密码。":
                    type.contains("ACCESS_DENIED")?"没有共享目录的读取权限。":
                    type.contains("NOT_FOUND")||type.contains("PATH")?"找不到中心库，请检查共享名和目录。":
                    e instanceof JSONException?"中心库格式不兼容，请检查电脑端同步结果。":"连接失败，请检查 NAS 地址和网络。";
                main.post(()->{
                    if(serial!=request)return;
                    loading=false;status=message;zone=TOOLS;tool=source==null?1:0;
                    screen.invalidate();
                });
            }
        });
    }
    private void focus(){
        preview=null;detailPage=0;
        if(pending!=null)main.removeCallbacks(pending);
        Course c=selected();
        if(c!=null){
            final LibrarySource lib=source;
            pending=()->io.execute(()->{
                try(SmbLibrary smb=new SmbLibrary(lib)){
                    Lesson item=new Lesson(smb.json(c.file()));
                    main.post(()->{if(c==selected()){preview=item;screen.invalidate();}});
                }catch(Exception|LinkageError e){
                    main.post(()->{if(c==selected()){notice="暂时无法读取课程详情";screen.invalidate();}});
                }
            });
            main.postDelayed(pending,320);
        }
        screen.invalidate();
    }
    private void open(){
        Course c=selected();if(c==null||loading)return;
        Intent i=new Intent(this,StudyActivity.class);
        i.putExtra("revision",c.revision);i.putExtra("course",c.id);
        i.putExtra("title",c.title);i.putExtra("album",c.album);
        i.putExtra("duration",c.duration);
        startActivity(i);
    }
    private void connect(){
        if(loading)return;
        String[] choices=source==null?new String[]{"手动输入 SMB 地址","从电脑安全配对"}:
            new String[]{"切换 SMB 课程库","从电脑安全配对","忘记此连接"};
        dialog=new AlertDialog.Builder(this).setTitle("连接课程库").setItems(choices,(d,n)->{
            if(n==0)form();else if(n==1)pair();
            else dialog=new AlertDialog.Builder(this).setTitle("忘记此连接？")
                .setMessage("只移除这台电视保存的连接。NAS 课程和视频不会改变。")
                .setNegativeButton("取消",null).setPositiveButton("忘记",(x,y)->{
                    ++request;vault.forget();source=null;all.clear();names.clear();albums.clear();
                    status="";zone=TOOLS;tool=1;focus();
                }).show();
        }).show();
    }
    private EditText field(LinearLayout box,String hint,String value,boolean password){
        EditText f=new EditText(this);f.setHint(hint);f.setSingleLine();
        f.setInputType(InputType.TYPE_CLASS_TEXT|(password?InputType.TYPE_TEXT_VARIATION_PASSWORD:
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS|InputType.TYPE_TEXT_VARIATION_URI));
        f.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        f.setText(value);f.setSelectAllOnFocus(true);box.addView(f);return f;
    }
    private void form(){
        LinearLayout box=new LinearLayout(this);box.setOrientation(LinearLayout.VERTICAL);box.setPadding(48,16,48,16);
        EditText addr=field(box,"smb://主机/共享名/中心库",source==null?"smb://":source.address,false);
        EditText user=field(box,"用户名",source==null?"":source.user,false);
        EditText pass=field(box,"SMB 密码","",true);
        dialog=new AlertDialog.Builder(this).setTitle("SMB 课程库").setView(box).setNegativeButton("取消",null)
            .setPositiveButton("连接",null).create();
        dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        dialog.show();AlertDialog d=dialog;
        d.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{
            try{
                LibrarySource s=new LibrarySource(addr.getText().toString(),user.getText().toString(),pass.getText().toString());
                if(s.password.isEmpty()&&source!=null&&source.address.equals(s.address)&&source.user.equals(s.user))s=source;
                pass.setText("");d.dismiss();load(s,true);
            }catch(IllegalArgumentException ex){addr.setError("请填写完整 SMB 共享地址");}
        });
    }
    private void pair(){
        Pairing session=new Pairing();pairing=session;
        AlertDialog d=new AlertDialog.Builder(this).setTitle("从电脑安全配对")
            .setMessage("正在生成一次性配对码…").setNegativeButton("取消",null).create();
        dialog=d;
        d.setOnDismissListener(x->{session.close();if(pairing==session)pairing=null;});
        d.show();main.postDelayed(()->{if(d.isShowing())d.dismiss();},120000);
        session.start(new Pairing.Events(){
            public void ready(String id){main.post(()->{
                if(d.isShowing())d.setMessage("仅接受已授权的 ADB 连接。两分钟后自动关闭。\n\n配对码  "+id);
            });}
            public void received(LibrarySource s){main.post(()->{
                if(d.isShowing()){d.dismiss();load(s,true);}
            });}
            public void failed(){main.post(()->{if(d.isShowing())d.setMessage("配对失败，请重新开始。");});}
        });
    }
    private void switchAlbum(int next){
        if(next==album)return;
        selectedIds.put(names.get(album),selected().id);
        album=next;
        index=0;
        String last=selectedIds.get(names.get(album));
        if(last!=null)for(int i=0;i<rows().size();i++){
            if(rows().get(i).id.equals(last)){index=i;break;}
        }
        notice="";focus();
    }
    @Override public boolean onKeyDown(int k,KeyEvent e){
        boolean ok=Board.ok(k),left=k==KEYCODE_DPAD_LEFT,right=k==KEYCODE_DPAD_RIGHT;
        if(e.getRepeatCount()>0&&(ok||left||right||k==KEYCODE_BACK||k==KEYCODE_MENU))return true;
        if(k==KEYCODE_MENU){connect();return true;}
        if(k==KEYCODE_BACK){
            if(zone==TOOLS&&!all.isEmpty())zone=returnZone;
            else if(zone==DETAILS||zone==SIDEBAR)zone=LIST;
            else return super.onKeyDown(k,e);
        }else if(ok){
            if(zone==TOOLS){if(tool==1||source==null)connect();else if(!loading)load(source,false);}
            else if(zone==SIDEBAR)zone=LIST;else open();
        }else if(left||right){
            if(zone==TOOLS)tool=source==null?1:left?0:1;
            else if(!all.isEmpty()){
                if(zone==LIST)zone=left?SIDEBAR:DETAILS;
                else if((right&&zone==SIDEBAR)||(left&&zone==DETAILS))zone=LIST;
            }
        }else if(k==KEYCODE_DPAD_UP||k==KEYCODE_DPAD_DOWN||k==KEYCODE_PAGE_UP||k==KEYCODE_PAGE_DOWN){
            int step=k==KEYCODE_DPAD_UP?-1:k==KEYCODE_DPAD_DOWN?1:k==KEYCODE_PAGE_UP?-5:5;
            if(zone==TOOLS){
                if(step>0&&!all.isEmpty()&&e.getRepeatCount()==0)zone=returnZone;
            }else if(zone==DETAILS){
                detailPage=Board.clamp(detailPage+Integer.signum(step),screen.pageCount()-1);
            }else if(!all.isEmpty()){
                int current=zone==SIDEBAR?album:index;
                if(current==0&&k==KEYCODE_DPAD_UP&&e.getRepeatCount()==0){
                    returnZone=zone;zone=TOOLS;tool=0;
                }else if(zone==SIDEBAR)switchAlbum(Board.clamp(album+step,names.size()-1));
                else{
                    int next=Board.clamp(index+step,rows().size()-1);
                    if(next!=index){index=next;notice="";focus();}
                }
            }
        }else return super.onKeyDown(k,e);
        screen.invalidate();return true;
    }

    private final class Shelf extends Board {
        Shelf(){super(LibraryActivity.this);}
        private Course detailItem;
        private String detailSummary;
        private TextPages details;
        int pageCount(){return details==null?1:details.count();}
        private void append(android.text.SpannableStringBuilder text,String value,int size,int color,boolean bold){
            if(value.isEmpty())return;
            if(text.length()>0)text.append('\n');
            int from=text.length();
            text.append(value);
            int flags=android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE;
            text.setSpan(new android.text.style.AbsoluteSizeSpan(size),from,text.length(),flags);
            text.setSpan(new android.text.style.ForegroundColorSpan(color),from,text.length(),flags);
            if(bold)text.setSpan(new android.text.style.StyleSpan(android.graphics.Typeface.BOLD),from,text.length(),flags);
        }
        @Override void paint(){
            background();
            mark(42,28,45);strong("课程导航",100,59,200,26,PAPER);
            if(!all.isEmpty()){
                label(all.size()+" 门课   /   "+(names.size()-(names.contains("继续学习")?2:1))+" 个专辑",233,57,370,17,SOFT);
                dot(799,51,4,status.isEmpty()?AQUA:WARN);
                label(loading?"正在读取":status.isEmpty()?"中心库 · 只读":"连接异常",813,57,163,16,status.isEmpty()?AQUA:WARN);
            }
            if(source!=null)button("刷新",979,29,90,zone==TOOLS&&tool==0,false);
            button(source==null?"连接课程库":"切换课程库",1084,29,154,zone==TOOLS&&tool==1,false);
            rule(42,93,1238);
            if(all.isEmpty()){
                mark(594,214,92);
                center(loading?"正在读取课程库":source==null?"在电视上打开课程库":"暂时无法打开课程库",100,365,1080,32,PAPER);
                center(status.isEmpty()?"连接 NAS 后，即可一边看视频，一边阅读字幕、大纲、解读和回顾。":status,
                    86,412,1108,21,SOFT);
                center(source==null?"按确定连接   ·   也可按菜单键设置":"按确定重试   ·   菜单键切换课程库",90,492,1100,18,AQUA);
                describe("课程导航 "+(status.isEmpty()?"连接课程库":status));return;
            }
            label("我的专辑",46,133,200,18,SOFT);
            int start=clamp(album-3,names.size()-7);
            for(int n=start;n<names.size()&&n<start+7;n++){
                int y=152+(n-start)*69;
                boolean chosen=album==n,active=zone==SIDEBAR&&chosen;
                if(chosen)rect(38,y,341,y+63,11,active?PAPER:0xff1e4351);
                if(chosen&&!active)rect(38,y+12,42,y+51,2,AQUA);
                wrap(names.get(n),51,y+3,239,57,18,16,active?NIGHT:chosen?AQUA:PAPER,chosen);
                center(""+albums.get(n).size(),290,y+37,46,16,active?PANEL:SOFT);
            }
            if(names.size()>7)track(44,648,290,(album+1f)/names.size(),SOFT);
            String albumTitle=names.get(album);
            int headingSize=20;
            while(headingSize>16&&layout(albumTitle,406,headingSize,PAPER,3,true).getLineCount()>1)headingSize--;
            wrap(albumTitle,361,96,406,52,headingSize,16,PAPER,true);
            label((index+1)+" / "+rows().size(),773,132,108,17,SOFT);
            int top=clamp(index-2,rows().size()-5);
            for(int i=top;i<rows().size()&&i<top+5;i++){
                Course c=rows().get(i);int y=152+(i-top)*100;
                boolean active=i==index&&zone==LIST;
                if(i==index)rect(355,y,868,y+94,13,active?PAPER:RAISED);
                else if(i<top+4)rule(365,y+97,857);
                long pos=position(c);
                String count=c.order>=1&&c.order<999?number((int)c.order):number(i+1);
                center(count,361,y+50,46,19,active?0xff1a6c69:i==index?AQUA:SOFT);
                boolean tall=layout(c.title,440,18,PAPER,4,true).getLineCount()>2;
                wrap(c.title,415,y+4,440,tall?81:60,21,16,active?NIGHT:PAPER,true);
                if(!tall){
                    String sub=c.length()+"   ·   "+(pos>0?"续播 "+clock(pos):c.mediaLabel())+
                        (c.study?"   ·   含学习资料":"");
                    label(sub,415,y+81,440,16,active?0xff405a6b:SOFT);
                }
                if(pos>0&&c.duration>0)track(415,y+86,250,(float)pos/c.duration,active?0xff08756b:AQUA);
            }
            Course c=selected();
            rect(887,113,1244,648,18,PANEL);
            if(zone==DETAILS)edge(887,113,1244,648,18,AQUA);
            String description=preview==null?fallback(notice,"正在读取…"):fallback(preview.summary,
                preview.pages.get(CAPTIONS).isEmpty()?"这门课还没有课程概览。":preview.pages.get(CAPTIONS).get(0).title);
            if(c!=detailItem||!description.equals(detailSummary)){
                detailItem=c;detailSummary=description;
                android.text.SpannableStringBuilder text=new android.text.SpannableStringBuilder();
                append(text,c.title,23,PAPER,true);
                if(!c.title.equals(c.original))append(text,c.original,18,SOFT,false);
                append(text,c.group.isEmpty()?c.album:c.group+" · "+c.album,18,AQUA,false);
                append(text,"本节内容",19,SOFT,true);
                append(text,description,20,PAPER,false);
                details=new TextPages(ReadingPane.layout(text,317,19,PAPER,false),396);
            }
            detailPage=clamp(detailPage,pageCount()-1);
            label("课程概览",907,150,163,18,AQUA);
            if(pageCount()>1)label((detailPage+1)+" / "+pageCount()+" 页",1116,150,112,17,PAPER);
            details.draw(this,detailPage,907,165);
            rule(907,567,1223);
            long elapsed=position(c);
            String media=c.mediaLabel()+"   ·   "+c.length()+(elapsed>0?"   ·   续播 "+clock(elapsed):"");
            wrap(media,907,571,310,32,17,15,PAPER,false);
            label(pageCount()>1?(zone==DETAILS?"↑ ↓ 翻页     ← 回到课程":"按 → 阅读完整概览"):
                (c.text?"有字幕":"暂无字幕")+(c.study?"   ·   有学习资料":""),907,627,320,17,zone==DETAILS||pageCount()>1?AQUA:SOFT);
            String keys=zone==TOOLS?"← → 选择     确定 执行     ↓ 返回":
                zone==SIDEBAR?"↑ ↓ 选择专辑     → 进入课程     返回 回到课程":
                zone==DETAILS?"↑ ↓ 翻页     ← 返回课程     确定 打开课程":
                "← 专辑     ↑ ↓ 选择课程     → 概览     确定 打开     菜单 连接设置";
            label(keys,42,687,755,18,SOFT);
            if(!status.isEmpty())wrap(status,815,657,425,54,16,15,WARN,false);
            describe("课程导航 "+all.size()+" 门课 "+names.get(album)+" 第 "+(index+1)+" 项 "+
                (zone==LIST?"课程":zone==SIDEBAR?"专辑":zone==DETAILS?"概览 "+(detailPage+1)+"/"+pageCount():"工具"));
        }
    }
}
