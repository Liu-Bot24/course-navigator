package dev.liuqi.coursenavigator.tv;

import android.app.Activity;
import android.content.Context;
import android.graphics.*;
import android.text.*;
import android.util.LruCache;
import android.view.*;
import android.widget.FrameLayout;
import java.util.Locale;

/** The TV is a 1280 x 720 logical stage. Keep controls inside its safe margins. */
abstract class Board extends View {
    static final int NIGHT=0xff0b1422, PANEL=0xff122337, RAISED=0xff1d354d,
        PAPER=0xfff1f6ff, SOFT=0xffa6bbd1, AQUA=0xff60e4cb, BLUE=0xff85b9ff,
        LINE=0xff294159, WARN=0xffffce8b;
    static final Typeface NORMAL=Typeface.create("sans-serif",Typeface.NORMAL);
    static final Typeface BOLD=Typeface.create("sans-serif-medium",Typeface.BOLD);
    static final Typeface NUM=Typeface.create("sans-serif",Typeface.NORMAL);
    final Paint brush=new Paint(Paint.ANTI_ALIAS_FLAG|Paint.FILTER_BITMAP_FLAG);
    final TextPaint pen=new TextPaint(Paint.ANTI_ALIAS_FLAG|Paint.SUBPIXEL_TEXT_FLAG);
    final LruCache<String,StaticLayout> layouts=new LruCache<>(180);
    final Bitmap logo;
    Canvas g;
    float scale=1,x0=0,y0=0;

    Board(Context c){
        super(c);
        logo=BitmapFactory.decodeResource(getResources(),R.drawable.icon);
        setFocusable(true);setFocusableInTouchMode(true);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
    }
    static void immersive(Activity activity){
        activity.getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_FULLSCREEN|
            View.SYSTEM_UI_FLAG_HIDE_NAVIGATION|View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY|
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE|View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN|View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }
    @Override protected void onSizeChanged(int w,int h,int ow,int oh){
        scale=Math.min(w/1280f,h/720f);x0=(w-scale*1280)/2;y0=(h-scale*720)/2;
    }
    @Override protected void onDraw(Canvas canvas){
        g=canvas;g.save();g.translate(x0,y0);g.scale(scale,scale);paint();g.restore();g=null;
    }
    abstract void paint();
    void background(){
        brush.setShader(new LinearGradient(0,0,1280,640,0xff112942,NIGHT,Shader.TileMode.CLAMP));
        g.drawRect(0,0,1280,720,brush);brush.setShader(null);
    }
    void rect(float l,float t,float r,float b,float rad,int c){
        brush.setColor(c);brush.setStyle(Paint.Style.FILL);
        g.drawRoundRect(l,t,r,b,rad,rad,brush);
    }
    void edge(float l,float t,float r,float b,float rad,int c){
        brush.setColor(c);brush.setStyle(Paint.Style.STROKE);brush.setStrokeWidth(3);
        g.drawRoundRect(l,t,r,b,rad,rad,brush);brush.setStyle(Paint.Style.FILL);
    }
    void rule(float l,float y,float r){rect(l,y,r,y+1,0,LINE);}
    void dot(float x,float y,float r,int c){brush.setColor(c);g.drawCircle(x,y,r,brush);}
    void mark(float x,float y,float size){
        brush.setColor(Color.WHITE);g.drawBitmap(logo,null,new RectF(x,y,x+size,y+size),brush);
    }
    void text(String label,float x,float baseline,float width,int size,int color,Typeface font){
        if(label==null||label.isEmpty()||width<=0)return;
        pen.setColor(color);pen.setTypeface(font);pen.setTextSize(size);pen.setTextAlign(Paint.Align.LEFT);
        g.drawText(TextUtils.ellipsize(label.replace('\n',' '),pen,width,TextUtils.TruncateAt.END).toString(),x,baseline,pen);
    }
    void label(String s,float x,float y,float width,int size,int color){text(s,x,y,width,size,color,NORMAL);}
    void strong(String s,float x,float y,float width,int size,int color){text(s,x,y,width,size,color,BOLD);}
    void center(String s,float x,float y,float w,int size,int color){
        pen.setTextSize(size);pen.setTypeface(BOLD);
        String v=TextUtils.ellipsize(s,pen,w,TextUtils.TruncateAt.END).toString();
        strong(v,x+(w-pen.measureText(v))/2,y,w+1,size,color);
    }
    StaticLayout layout(String s,int width,int size,int color,int lines,boolean bold){
        String key=width+":"+size+":"+color+":"+lines+":"+bold+":"+s;
        StaticLayout l=layouts.get(key);if(l!=null)return l;
        TextPaint p=new TextPaint(Paint.ANTI_ALIAS_FLAG|Paint.SUBPIXEL_TEXT_FLAG);
        p.setTextSize(size);p.setColor(color);p.setTypeface(bold?BOLD:NORMAL);
        l=StaticLayout.Builder.obtain(s,0,s.length(),p,width).setIncludePad(false)
            .setBreakStrategy(bold?Layout.BREAK_STRATEGY_BALANCED:Layout.BREAK_STRATEGY_SIMPLE).setLineSpacing(3,1)
            .setMaxLines(lines).setEllipsize(TextUtils.TruncateAt.END).build();
        layouts.put(key,l);return l;
    }
    /** Wrap a compact label before reducing its size. Full titles remain available in Details. */
    void wrap(String value,int x,int y,int width,int height,int size,int min,int color,boolean bold){
        if(value==null||value.isEmpty())return;
        StaticLayout lines=null;
        for(int n=size;n>=min;n--){
            lines=layout(value,width,n,color,Integer.MAX_VALUE,bold);
            if(lines.getHeight()<=height)break;
        }
        if(lines.getHeight()>height){
            int count=1;
            while(count<lines.getLineCount()&&lines.getLineBottom(count)<=height)count++;
            lines=layout(value,width,min,color,count,bold);
        }
        draw(lines,x,y+Math.max(0,(height-lines.getHeight())/2));
    }
    void draw(StaticLayout layout,float x,float y){
        g.save();g.translate(x,y);layout.draw(g);g.restore();
    }
    int paragraph(String s,float x,float y,int width,int size,int color,int lines,boolean bold){
        if(s==null||s.isEmpty())return 0;
        StaticLayout l=layout(s,width,size,color,lines,bold);
        draw(l,x,y);return l.getHeight();
    }
    void button(String s,float x,float y,float width,boolean focus,boolean active){
        rect(x,y,x+width,y+42,12,focus?PAPER:active?0xff214b57:RAISED);
        center(s,x,y+28,width,17,focus?NIGHT:active?AQUA:PAPER);
    }
    void track(float x,float y,float width,float fraction,int color){
        rect(x,y,x+width,y+4,2,0xff334b62);
        rect(x,y,x+width*Math.max(0,Math.min(1,fraction)),y+4,2,color);
    }
    static int clamp(int n,int max){return Math.max(0,Math.min(n,max));}
    static String number(int n){return String.format(Locale.ROOT,"%02d",n);}
    static boolean ok(int k){return k==KeyEvent.KEYCODE_DPAD_CENTER||k==KeyEvent.KEYCODE_ENTER||k==KeyEvent.KEYCODE_NUMPAD_ENTER;}
    void describe(String value){
        if(!value.contentEquals(getContentDescription()==null?"":getContentDescription()))setContentDescription(value);
    }
}
