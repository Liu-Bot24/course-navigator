package dev.liuqi.coursenavigator.tv;

import android.graphics.*;
import android.text.*;
import android.text.style.*;
import android.util.LruCache;
import java.util.*;
import java.util.regex.*;
import static dev.liuqi.coursenavigator.tv.Board.*;
import static dev.liuqi.coursenavigator.tv.Courses.*;

/** Study material and remote reading state. Uses the board's 1280 x 720 logical coordinates. */
final class ReadingPane {
    static final int LEFT=32, TOP=86;
    private static final int RIGHT=1248, INSET=26, BODY_TOP=110, BODY_BOTTOM=628;
    private static final int BODY_HEIGHT=BODY_BOTTOM-BODY_TOP;
    private static final Pattern EMPHASIS=Pattern.compile("\\*\\*([^*]+)\\*\\*");
    private final Board b;
    private final int[] cursor=new int[TABS.length], leaf=new int[TABS.length];
    private final LruCache<Line,Block> blocks=new LruCache<>(24);
    private final LruCache<Line,String> excerpts=new LruCache<>(32);
    private boolean large,held,textOnly;
    private int tab;
    private TranscriptMode language=TranscriptMode.BOTH;

    ReadingPane(Board board){b=board;}
    TranscriptMode language(){return language;}
    void language(TranscriptMode next){
        if(language==next)return;
        language=next;
        blocks.evictAll();excerpts.evictAll();
        leaf[CAPTIONS]=0;
    }

    void hold(){held=true;}
    void resize(boolean expand,Lesson lesson){
        if(large==expand)return;
        // Reflow from the first visible character instead of returning to the
        // beginning of a manually selected passage.
        if(empty(lesson)){size(expand);return;}
        Line line=selected(lesson);
        Block old=block(line);
        int offset=old.body.getLineStart(old.starts[clamp(page(),old.starts.length-1)]);
        size(expand);
        Block next=block(line);
        int anchor=next.body.getLineForOffset(offset);
        int i=Arrays.binarySearch(next.starts,anchor);
        leaf[tab]=i>=0?i:Math.max(0,-i-2);
    }
    int videoWidth(){return large?448:592;}
    int videoHeight(){return videoWidth()*9/16;}
    private int left(){return textOnly?364:LEFT+videoWidth()+20;}
    void textOnly(){
        textOnly=true;
        size(true);
    }
    private int width(){return RIGHT-left()-INSET*2;}
    int tab(){return tab;}
    int index(){return cursor[tab];}
    int page(){return leaf[tab];}
    boolean large(){return large;}
    boolean held(){return held;}
    void size(boolean expand){
        if(large==expand)return;
        large=expand;
        blocks.evictAll();
        Arrays.fill(leaf,0);
    }
    void select(int which){
        if(tab!=which){tab=which;held=false;}
    }
    void resume(){held=false;}
    boolean empty(Lesson lesson){return lesson==null||lesson.pages.get(tab).isEmpty();}
    Line selected(Lesson lesson){return lesson.pages.get(tab).get(index());}

    private Block block(Line line){
        Block result=blocks.get(line);
        if(result==null){result=new Block(line);blocks.put(line,result);}
        return result;
    }

    void sync(Lesson lesson,long position,long duration,boolean playable){
        if(!playable||held||empty(lesson)||!lesson.timed(tab))return;
        int i=lesson.at(tab,position);
        cursor[tab]=Math.max(0,i);
        if(i<0){leaf[tab]=0;return;}
        Line line=selected(lesson);
        Block block=block(line);
        leaf[tab]=block.starts.length==1?0:StudyText.pageAt(position,line.start,
            lesson.sectionEnd(tab,i,duration),block.starts,block.body.getLineCount());
    }

    /** Return false only for Up at the very top. Entering the reader alone never stops following. */
    boolean move(Lesson lesson,int direction){
        if(empty(lesson))return false;
        int next=page()+direction;
        if(next>=0&&next<block(selected(lesson)).starts.length){
            leaf[tab]=next;
        }else{
            int target=index()+direction;
            if(target<0)return false;
            if(target>=lesson.pages.get(tab).size())return true;
            cursor[tab]=target;
            leaf[tab]=direction>0?0:block(selected(lesson)).starts.length-1;
        }
        held=true;
        return true;
    }
    void skip(Lesson lesson,int delta){
        if(empty(lesson))return;
        int next=clamp(index()+delta,lesson.pages.get(tab).size()-1);
        if(index()!=next){cursor[tab]=next;leaf[tab]=0;held=true;}
    }

    static StaticLayout layout(CharSequence text,int width,int size,int color,boolean bold){
        TextPaint paint=new TextPaint(Paint.ANTI_ALIAS_FLAG|Paint.SUBPIXEL_TEXT_FLAG);
        paint.setTypeface(bold?BOLD:NORMAL);paint.setTextSize(size);paint.setColor(color);
        return StaticLayout.Builder.obtain(text,0,text.length(),paint,width).setIncludePad(false)
            .setBreakStrategy(Layout.BREAK_STRATEGY_SIMPLE).setLineSpacing(6,1).build();
    }

    private static void span(SpannableStringBuilder text,Object style,int from){
        if(text.length()>from)text.setSpan(style,from,text.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    }
    private static final int SECTION=0xffffd596, SUBTITLE=0xff7de9d6, KEY=0xff92cdff;
    private static final int BODY=0xffe5eef9;

    private static void inline(SpannableStringBuilder text,String raw,boolean highlight){
        Matcher bold=EMPHASIS.matcher(raw);
        int i=0;
        while(bold.find()){
            text.append(raw,i,bold.start());
            int start=text.length();
            text.append(bold.group(1));
            span(text,new StyleSpan(Typeface.BOLD),start);
            if(highlight)span(text,new ForegroundColorSpan(KEY),start);
            i=bold.end();
        }
        text.append(raw,i,raw.length());
    }
    private static final class Subhead extends StyleSpan {Subhead(){super(Typeface.BOLD);}}
    private static void appendProse(SpannableStringBuilder text,String raw){
        boolean afterHeading=false;
        for(String paragraph:raw.split("\n")){
            String part=paragraph.trim();
            if(part.isEmpty())continue;
            String heading=StudyText.heading(part);
            if(text.length()>0){
                text.append('\n');
                if(!afterHeading){
                    int gap=text.length();
                    text.append('\n');
                    span(text,new AbsoluteSizeSpan(heading==null?4:10),gap);
                }
            }
            afterHeading=heading!=null;
            int from=text.length();
            if(heading!=null){
                inline(text,heading,false);
                span(text,new Subhead(),from);
                span(text,new ForegroundColorSpan(SUBTITLE),from);
                span(text,new RelativeSizeSpan(part.startsWith("## ")?1.16f:1.09f),from);
            }else{
                String prefix=StudyText.listPrefix(part);
                if(!prefix.isEmpty()){
                    text.append(prefix.startsWith("*")||prefix.startsWith("-")?"•  ":prefix);
                    span(text,new ForegroundColorSpan(SUBTITLE),from);
                    inline(text,part.substring(prefix.length()),true);
                    span(text,new LeadingMarginSpan.Standard(0,30),from);
                }else{
                    int lead=StudyText.leadEnd(part);
                    if(lead>0){
                        text.append(part,0,lead);
                        span(text,new ForegroundColorSpan(SUBTITLE),from);
                        span(text,new StyleSpan(Typeface.BOLD),from);
                    }
                    inline(text,part.substring(lead),true);
                }
            }
        }
    }

    /** Measure the exact styled lines we will draw. No text is truncated or copied between pages. */
    private final class Block {
        final StaticLayout heading,body;
        final int[] starts;
        final int offset,indent;
        final boolean divider;

        Block(Line line){
            indent=Math.min(line.depth,6)*12;
            int w=width()-indent;
            boolean caption=tab==CAPTIONS;
            boolean story=tab==DETAIL||tab==RECAP;
            SpannableStringBuilder head=new SpannableStringBuilder(),content=new SpannableStringBuilder();
            if(line.start>=0){
                head.append(clock(line.start));
                span(head,new ForegroundColorSpan(story?BLUE:AQUA),0);
                span(head,new AbsoluteSizeSpan(large?21:19),0);
            }
            if(!caption&&!line.title.isEmpty()){
                if(head.length()>0)head.append("   ");
                int start=head.length();
                inline(head,line.title,false);
                span(head,new StyleSpan(Typeface.BOLD),start);
                span(head,new AbsoluteSizeSpan(story?(large?33:29):(large?29:26)),start);
                span(head,new ForegroundColorSpan(story?SECTION:PAPER),start);
            }
            StaticLayout h=head.length()==0?null:layout(head,w,large?29:26,PAPER,true);
            if(h!=null&&h.getLineCount()>2){
                content.append(head);
                span(content,new Subhead(),0);
                h=null;
            }
            heading=h;
            divider=story&&heading!=null&&!line.title.isEmpty()&&!line.body.isEmpty();
            offset=heading==null?0:heading.getHeight()+(divider?24:caption?8:13);
            if(caption){
                content.append(language.first(line));
                String translated=language.second(line);
                if(!translated.isEmpty()){
                    content.append('\n');
                    int from=content.length();content.append(translated);
                    span(content,new ForegroundColorSpan(AQUA),from);
                }
            }else appendProse(content,line.body);
            body=layout(content,w,large?26:23,story?BODY:PAPER,false);
            int n=body.getLineCount(),first=0;
            List<Integer> cuts=new ArrayList<>();
            while(first<n){
                cuts.add(first);
                int stop=first+1;
                while(stop<n&&body.getLineBottom(stop)-body.getLineTop(first)<=BODY_HEIGHT-offset)stop++;
                if(stop==n)break;
                int tail=stop-1;
                while(tail>first&&blank(tail))tail--;
                int start=body.getLineStart(tail),end=body.getLineEnd(tail);
                Subhead[] headings=content.getSpans(start,end,Subhead.class);
                if(headings.length>0){
                    int anchor=body.getLineForOffset(content.getSpanStart(headings[0]));
                    if(anchor>first)stop=anchor;
                }else if(tail>first&&blank(tail-1)&&!blank(stop)){
                    stop=tail;
                }
                first=stop;
                while(first<n&&blank(first))first++;
            }
            balanceTail(cuts,content);
            starts=new int[Math.max(1,cuts.size())];
            for(int i=0;i<cuts.size();i++)starts[i]=cuts.get(i);
        }
        // Avoid leaving the final sentence by itself. Prefer a paragraph start
        // near the middle of the last two pages, keeping a heading with its text.
        private void balanceTail(List<Integer> cuts,SpannableStringBuilder text){
            int last=cuts.size()-1;
            if(last<1)return;
            int a=cuts.get(last-1),split=cuts.get(last);
            int height=BODY_HEIGHT-offset,top=body.getLineTop(a),bottom=body.getHeight();
            if(bottom-body.getLineTop(split)>=height/2)return;
            int best=split,score=Integer.MAX_VALUE;
            for(int line=a+1;line<=split;line++){
                int y=body.getLineTop(line);
                if(blank(line)||bottom-y>height||y-top>height)continue;
                int prev=line-1;
                while(prev>a&&blank(prev))prev--;
                if(text.getSpans(body.getLineStart(prev),body.getLineEnd(prev),Subhead.class).length>0)continue;
                int cost=Math.abs((y-top)-(bottom-y))+(blank(line-1)?0:height/3);
                if(cost<score){best=line;score=cost;}
            }
            cuts.set(last,best);
        }
        private boolean blank(int line){
            return body.getLineStart(line)+1==body.getLineEnd(line)
                &&body.getText().charAt(body.getLineStart(line))=='\n';
        }
        int draw(int page,int x){
            x+=indent;
            if(heading!=null)b.draw(heading,x,BODY_TOP);
            if(divider)b.rule(x,BODY_TOP+heading.getHeight()+10,RIGHT-INSET);
            if(body.getText().length()==0)return BODY_TOP+offset;
            int top=body.getLineTop(starts[page]);
            int last=page+1<starts.length?starts[page+1]-1:body.getLineCount()-1;
            while(last>starts[page]&&blank(last))last--;
            int height=body.getLineBottom(last)-top;
            int y=BODY_TOP+offset;
            b.g.save();
            b.g.clipRect(x,y,RIGHT-INSET,Math.min(BODY_BOTTOM,y+height));
            b.draw(body,x,y-top);
            b.g.restore();
            return y+height;
        }
    }

    private void captionHeader(Lesson lesson,boolean reading,boolean playable,long position,int x){
        Line line=selected(lesson);
        boolean playing=playable&&position>=line.start&&position<line.end;
        int stateX=x+(line.start>=3600000?105:75);
        String state=language.missing(line)?"本句仅原文":playing?"当前播放":reading||held?"已选":"";
        b.label(state,stateX,BODY_TOP+21,126,17,playing?AQUA:SOFT);
        int right=RIGHT-INSET;
        if(!lesson.bilingual){
            b.label("仅原文",right-66,BODY_TOP+21,66,18,SOFT);
            return;
        }
        int sx=right-193;
        for(int i=0;i<3;i++){
            int left=sx+65*i;
            boolean active=language.ordinal()==i;
            if(active)b.rect(left,BODY_TOP-5,left+59,BODY_TOP+29,8,reading?AQUA:RAISED);
            b.center(MODES[i],left,BODY_TOP+19,59,17,active?(reading?NIGHT:AQUA):SOFT);
        }
        if(reading)b.label("→ 切换",sx-72,BODY_TOP+20,70,17,PAPER);
    }

    private void captionPreview(List<Line> lines,int x,int y,int w,long position,boolean playable){
        for(int i=index()+1;i<lines.size()&&y+48<=BODY_BOTTOM;i++){
            Line next=lines.get(i);
            int gutter=next.start>=3600000?107:78;
            String first=language.first(next),second=language.second(next);
            if(language.missing(next))first="原文 · "+first;
            int font=large?22:20;
            StaticLayout top=b.layout(first,w-gutter,font,SOFT,Integer.MAX_VALUE,false);
            StaticLayout bottom=second.isEmpty()?null:b.layout(second,w-gutter,font,SOFT,Integer.MAX_VALUE,false);
            int height=top.getHeight()+(bottom==null?0:bottom.getHeight()+4);
            if(y+14+height>BODY_BOTTOM)break;
            b.rule(x,y,RIGHT-INSET);
            y+=14;
            boolean current=playable&&position>=next.start&&position<next.end;
            b.text(clock(next.start),x,y+19,gutter-5,18,current?AQUA:SOFT,NUM);
            b.draw(top,x+gutter,y);
            if(bottom!=null)b.draw(bottom,x+gutter,y+top.getHeight()+4);
            y+=height+15;
        }
    }

    void paint(Lesson lesson,boolean focusTabs,boolean reading,boolean playable,boolean loading,long position){
        int x=left()+INSET;
        b.rect(left(),24,RIGHT,696,20,PANEL);
        float cell=(RIGHT-left()-24)/((float)TABS.length);
        for(int j=0;j<TABS.length;j++){
            float start=left()+12+j*cell;
            boolean focus=j==tab&&focusTabs;
            if(focus)b.rect(start+2,36,start+cell-2,81,11,PAPER);
            b.center(TABS[j],start,66,cell,20,focus?NIGHT:j==tab?AQUA:SOFT);
            if(j==tab&&!focus)b.rect(start+cell/2-24,81,start+cell/2+24,85,2,AQUA);
        }
        b.rule(left()+16,88,RIGHT-16);
        if(empty(lesson)){
            b.center(lesson==null?(loading?"正在读取…":"暂无资料"):"这门课暂无"+TABS[tab],x,355,width(),23,SOFT);
            return;
        }
        Block current=block(selected(lesson));
        int count=current.starts.length;
        leaf[tab]=clamp(page(),count-1);
        if(tab==CAPTIONS){
            int top=current.body.getLineTop(current.starts[page()]);
            int end=page()+1<count?current.starts[page()+1]:current.body.getLineCount();
            int height=current.body.getLineBottom(end-1)-top;
            int base=BODY_TOP+current.offset+height+10;
            b.rect(left()+12,97,RIGHT-12,base,12,reading?0xff20435a:0xff19344b);
            if(reading)b.edge(left()+12,97,RIGHT-12,base,12,held?PAPER:AQUA);
            captionHeader(lesson,reading,playable,position,x);
        }else if(reading)b.edge(left()+10,96,RIGHT-10,641,12,held?PAPER:AQUA);
        int bottom=current.draw(page(),x);
        List<Line> lines=lesson.pages.get(tab);
        if(page()==count-1){
            if(tab==CAPTIONS)captionPreview(lines,x,bottom+20,width(),position,playable);
            else preview(lines,x,bottom+20);
        }
        b.rule(left()+16,649,RIGHT-16);

        boolean follow=playable&&lesson.timed(tab);
        String mode=follow?(held?(reading?"手动浏览  ·  按返回跟随":"保留阅读位置"):"跟随播放"):tab==GUIDE?"整课导览":"自由阅读";
        if(follow&&!held)b.dot(x+5,672,5,AQUA);
        b.label(mode,x+(follow&&!held?20:0),679,width()-248,18,follow&&!held?AQUA:SOFT);
        String info=(index()+1)+" / "+lines.size()+(tab==CAPTIONS?" 句":" 段");
        if(count>1)info+="     "+(page()+1)+" / "+count+" 页";
        b.pen.setTextSize(18);b.pen.setTypeface(NUM);
        float labelWidth=b.pen.measureText(info);
        b.text(info,RIGHT-INSET-labelWidth,679,labelWidth+2,18,SOFT,NUM);
    }

    /** Look ahead using only the space left after the current, unabridged page. */
    private void preview(List<Line> lines,int x,int y){
        for(int i=index()+1;i<lines.size()&&y+55<=BODY_BOTTOM;i++){
            Line next=lines.get(i);
            int dx=Math.min(6,next.depth)*12,w=width()-dx;
            String title=next.title.replace("**","");
            String prefix=next.start<0?"":clock(next.start)+"    ";
            boolean nextSection=(tab==DETAIL||tab==RECAP)&&!title.isEmpty();
            if(nextSection)prefix="下一段    "+prefix;
            // A preview is optional. Never show a chopped-off sentence or heading.
            StaticLayout h=null,desc=null;
            if(!title.isEmpty()||!prefix.isEmpty())
                h=b.layout(prefix+title,w,large?22:20,SOFT,Integer.MAX_VALUE,!nextSection);
            int used=y+17+(h==null?0:h.getHeight()+6);
            if(used>BODY_BOTTOM)break;
            if(!next.body.isEmpty()){
                String text=excerpts.get(next);
                if(text==null){text=StudyText.preview(next.body);excerpts.put(next,text);}
                desc=b.layout(text,w,large?22:20,SOFT,Integer.MAX_VALUE,false);
                if(desc.getLineCount()>3||used+desc.getHeight()>BODY_BOTTOM)desc=null;
            }
            if(desc==null&&title.isEmpty())break;
            b.rule(x,y,RIGHT-INSET);
            if(h!=null)b.draw(h,x+dx,y+17);
            y=used;
            if(desc!=null){b.draw(desc,x+dx,y);y+=desc.getHeight();}
            if(desc==null&&!next.body.isEmpty())break;
            if(nextSection)break;
            y+=16;
        }
    }
}
