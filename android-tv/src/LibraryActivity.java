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
    private int album,index,zone=1,tool;
    private volatile int request;
    private boolean loading;
    private String status="",notice="";
    private Lesson preview;
    private Runnable pending;
    private static final int SIDEBAR=0, LIST=1, TOOLS=2;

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
                    if(changed){names.clear();album=index=0;}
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
        preview=null;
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
    @Override public boolean onKeyDown(int k,KeyEvent e){
        if(k==KEYCODE_MENU){if(e.getRepeatCount()==0)connect();return true;}
        if(k==KEYCODE_BACK){
            if(zone==TOOLS&&!all.isEmpty())zone=LIST;
            else if(index>0&&zone==LIST){index=0;focus();}
            else if(zone==LIST&&!all.isEmpty())zone=SIDEBAR;
            else{return super.onKeyDown(k,e);}
        }else if(Board.ok(k)){
            if(e.getRepeatCount()>0)return true;
            if(zone==TOOLS){if(tool==1||source==null)connect();else if(!loading)load(source,false);}
            else if(zone==SIDEBAR)zone=LIST;else open();
        }else if(k==KEYCODE_DPAD_LEFT||k==KEYCODE_DPAD_RIGHT){
            if(zone==TOOLS)tool=source==null?1:k==KEYCODE_DPAD_LEFT?0:1;
            else zone=k==KEYCODE_DPAD_LEFT?SIDEBAR:LIST;
        }else if(k==KEYCODE_DPAD_UP||k==KEYCODE_DPAD_DOWN||k==KEYCODE_PAGE_UP||k==KEYCODE_PAGE_DOWN){
            int step=k==KEYCODE_DPAD_UP?-1:k==KEYCODE_DPAD_DOWN?1:k==KEYCODE_PAGE_UP?-6:6;
            if(zone==TOOLS){if(step>0&&!all.isEmpty())zone=LIST;}
            else if(zone==SIDEBAR){
                if(step<0&&album==0){zone=TOOLS;tool=0;}
                else{album=Board.clamp(album+step,names.size()-1);index=0;notice="";focus();}
            }else if(!all.isEmpty()){
                if(index==0&&step<0){zone=TOOLS;tool=0;}
                else{index=Board.clamp(index+step,rows().size()-1);notice="";focus();}
            }
        }else return super.onKeyDown(k,e);
        screen.invalidate();return true;
    }

    private final class Shelf extends Board {
        Shelf(){super(LibraryActivity.this);}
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
                center(status.isEmpty()?"连接 NAS 后，即可一边看视频，一边阅读字幕、笔记和课程大纲。":status,
                    86,412,1108,21,SOFT);
                center(source==null?"按确定连接   ·   也可按菜单键设置":"按确定重试   ·   菜单键切换课程库",90,492,1100,18,AQUA);
                describe("课程导航 "+(status.isEmpty()?"连接课程库":status));return;
            }
            label("我的专辑",46,133,200,17,SOFT);
            int start=clamp(album-4,names.size()-9);
            for(int n=start;n<names.size()&&n<start+9;n++){
                float y=152+(n-start)*54;
                boolean chosen=album==n,active=zone==SIDEBAR&&chosen;
                if(chosen)rect(40,y,314,y+49,11,active?PAPER:0xff1e4351);
                if(chosen&&!active)rect(40,y+11,44,y+38,2,AQUA);
                String val=names.get(n);
                text(val,57,y+32,203,18,active?NIGHT:chosen?AQUA:PAPER,chosen?BOLD:NORMAL);
                center(""+albums.get(n).size(),264,y+31,42,15,active?PANEL:SOFT);
            }
            if(names.size()>9)track(46,648,262,(album+1f)/names.size(),SOFT);
            strong(names.get(album),345,133,423,20,PAPER);
            label((index+1)+" / "+rows().size(),788,132,100,16,SOFT);
            int top=clamp(index-2,rows().size()-6);
            for(int i=top;i<rows().size()&&i<top+6;i++){
                Course c=rows().get(i);float y=152+(i-top)*84;
                boolean active=i==index&&zone==LIST;
                if(i==index)rect(341,y,882,y+78,13,active?PAPER:RAISED);
                else if(i<top+5)rule(354,y+81,872);
                long pos=position(c);
                String count=c.order>=1&&c.order<999?number((int)c.order):number(i+1);
                center(count,352,y+46,45,19,active?0xff1a6c69:i==index?AQUA:SOFT);
                strong(c.title,410,y+32,450,20,active?NIGHT:PAPER);
                String sub=c.length()+"   ·   "+(pos>0?"续播 "+clock(pos):c.mediaLabel())+
                    (album==0?"   ·   "+c.album:c.study?"   ·   含学习资料":"");
                label(sub,410,y+59,450,15,active?0xff486477:SOFT);
                if(pos>0&&c.duration>0)track(410,y+69,190,(float)pos/c.duration,active?0xff08756b:AQUA);
            }
            Course c=selected();
            rect(910,114,1239,649,18,PANEL);
            label(fallback(c.group,"课程概览"),934,154,277,16,AQUA);
            int titleHeight=paragraph(c.title,934,177,280,23,PAPER,4,true);
            int y=191+titleHeight;
            if(!c.title.equals(c.original))y+=paragraph(c.original,934,y,278,15,SOFT,2,false)+12;
            rule(934,y+7,1213);
            label("本节内容",934,y+43,270,16,SOFT);
            String summary=preview==null?fallback(notice,"正在读取…"):fallback(preview.summary,
                preview.pages.get(0).isEmpty()?"这门课还没有学习资料。":preview.pages.get(0).get(0).title);
            paragraph(summary,934,y+61,279,18,PAPER,Math.max(2,(536-y-61)/26),false);
            rule(934,555,1213);
            label(c.mediaLabel()+"   ·   "+c.length(),934,590,272,17,BLUE);
            label((c.text?"有字幕":"暂无字幕")+(c.study?"   ·   有大纲与笔记":""),934,622,272,17,SOFT);
            label("← → 切换分栏      ↑ ↓ 选择      确定  打开      菜单  连接设置",45,689,845,16,SOFT);
            if(!status.isEmpty())label(status,815,689,420,16,WARN);
            describe("课程导航 "+all.size()+" 门课 "+names.get(album)+" 第 "+(index+1)+" 项 "+(zone==LIST?"课程":zone==SIDEBAR?"专辑":"工具"));
        }
    }
}
