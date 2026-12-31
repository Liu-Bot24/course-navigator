package dev.liuqi.coursenavigator.tv;

import java.util.*;
import org.json.*;

final class Courses {
    static String s(JSONObject o,String key){return o==null||o.isNull(key)?"":o.optString(key,"").trim();}
    static String fallback(String value,String backup){return value.isEmpty()?backup:value;}
    static String clock(long pos){
        long t=Math.max(0,pos)/1000;
        return t>=3600 ? String.format(Locale.ROOT,"%d:%02d:%02d",t/3600,t/60%60,t%60)
                       : String.format(Locale.ROOT,"%02d:%02d",t/60,t%60);
    }
    static long ms(JSONObject o,String key){return o==null?0:Math.round(Math.max(0,o.optDouble(key,0))*1000);}
    static final class Course {
        final String id,title,original,album,group,date,revision;
        final long duration;
        final double order;
        final boolean video,online,text,study;
        Course(JSONObject item,JSONObject groups)throws JSONException{
            id=item.getString("id");revision=item.getString("revision");
            if(!revision.matches("[a-f0-9]{64}"))throw new JSONException("Invalid revision");
            original=fallback(s(item,"title"),"未命名课程");
            title=fallback(s(item,"translated_title"),original);
            album=fallback(s(item,"collection_title"),"未归档");
            group=fallback(s(item,"collection_group_title"),s(groups,album));
            duration=ms(item,"duration");
            order=item.optDouble("course_index",item.optDouble("sort_order",Double.MAX_VALUE));
            date=s(item,"created_at");
            JSONObject h=item.getJSONObject("hashes");
            video=h.has("video");text=h.has("captions");study=h.has("study");
            online=item.optBoolean("online");
        }
        String length(){return duration>0?clock(duration):"时长未知";}
        String mediaLabel(){return video?"共享视频":online?"在线来源":"仅资料";}
        String file(){return "records/"+revision+".json";}
    }
    static List<Course> parse(JSONObject catalog)throws JSONException{
        if(catalog.optInt("format")!=1)throw new JSONException("Catalog version");
        JSONObject state=catalog.optJSONObject("library");
        JSONObject groups=state==null?null:state.optJSONObject("collection_group_assignments");
        List<String> order=names(state,"collection_order"),groupOrder=names(state,"collection_group_order");
        JSONObject items=catalog.getJSONObject("entries");
        List<Course> all=new ArrayList<>();
        for(Iterator<String> it=items.keys();it.hasNext();){
            String key=it.next();if(key.equals("@library"))continue;
            Course c=new Course(items.getJSONObject(key),groups);
            if(!c.id.equals(key))throw new JSONException("Mismatched item");
            all.add(c);
        }
        all.sort(Comparator.comparingInt((Course c)->rank(groupOrder,c.group)).thenComparing(c->c.group)
            .thenComparingInt(c->rank(order,c.album)).thenComparing(c->c.album)
            .thenComparingDouble(c->c.order).thenComparing(c->c.date,Comparator.reverseOrder()).thenComparing(c->c.title));
        return all;
    }
    static int rank(List<String> list,String key){int i=list.indexOf(key);return i<0?Integer.MAX_VALUE:i;}
    static List<String> names(JSONObject obj,String key){
        JSONArray a=obj==null?null:obj.optJSONArray(key);
        List<String> values=new ArrayList<>();
        if(a!=null)for(int i=0;i<a.length();i++)values.add(a.optString(i));
        return values;
    }

    static final int CAPTIONS=0, TIMELINE=1, OUTLINE=2, GUIDE=3, DETAIL=4, RECAP=5;
    static final String[] TABS={"字幕","时间轴","大纲","导览","解读","回顾"};
    static final String[] MODES={"双语","原文","译文","关闭"};
    /** The transcript and on-video captions are different reading surfaces. */
    enum TranscriptMode {
        BOTH("双语"), ORIGINAL("原文"), TRANSLATED("译文");
        final String label;
        TranscriptMode(String label){this.label=label;}
        static TranscriptMode load(int saved,boolean bilingual){
            if(!bilingual)return ORIGINAL;
            return saved==1?ORIGINAL:saved==2?TRANSLATED:BOTH;
        }
        TranscriptMode next(){
            return this==BOTH?ORIGINAL:this==ORIGINAL?TRANSLATED:BOTH;
        }
        String first(Line line){
            return this==TRANSLATED||line.title.isEmpty()?fallback(line.body,line.title):line.title;
        }
        String second(Line line){
            return this==BOTH&&!line.title.isEmpty()&&!line.title.equals(line.body)?line.body:"";
        }
        boolean missing(Line line){return this==TRANSLATED&&line.body.isEmpty();}
    }
    static final class Line {
        final long start,end;
        final String title,body;
        final int depth;
        Line(long start,long end,String title,String body,int depth){
            this.start=start;this.end=end;this.title=title;this.body=body;this.depth=depth;
        }
        String caption(int mode){
            if(mode==3)return "";
            if(mode==1)return title;
            if(mode==2)return fallback(body,title);
            return body.isEmpty()||body.equals(title)?title:title+"\n"+body;
        }
    }
    static final class Lesson {
        final ArrayList<List<Line>> pages=new ArrayList<>();
        final String movie,direct,summary;
        final boolean bilingual;
        Lesson(JSONObject r)throws JSONException{
            for(int i=0;i<TABS.length;i++)pages.add(new ArrayList<>());
            JSONObject info=r.getJSONObject("info"),m=info.optJSONObject("metadata");
            JSONObject cc=r.optJSONObject("captions"),tr=r.optJSONObject("translation"),study=r.optJSONObject("study");
            movie=s(r.optJSONObject("video"),"share");
            String link=fallback(s(m,"hls_manifest_url"),s(m,"stream_url"));
            direct=link.startsWith("https://")?link:"";
            summary=fallback(s(study,"one_line"),s(study,"context_summary"));
            JSONArray a=cc==null?null:cc.optJSONArray("transcript");
            JSONArray b=tr==null?null:tr.optJSONArray("translated_transcript");
            boolean pairs=false;
            if(a!=null)for(int i=0;i<a.length();i++){
                JSONObject v=a.getJSONObject(i),t=b==null?null:b.optJSONObject(i);
                long start=ms(v,"start"),end=ms(v,"end");
                String translated=t!=null&&Math.abs(ms(t,"start")-start)<=400&&Math.abs(ms(t,"end")-end)<=400?s(t,"text"):"";
                pairs|=!translated.isEmpty();
                pages.get(0).add(new Line(start,Math.max(start+200,end),s(v,"text"),translated,0));
            }
            bilingual=pairs;
            pages.get(CAPTIONS).sort(Comparator.comparingLong(l->l.start));
            if(study!=null){
                nodes(study.optJSONArray("time_map"),TIMELINE,0,-1);
                pages.get(TIMELINE).sort(Comparator.comparingLong(l->l.start));
                nodes(study.optJSONArray("outline"),OUTLINE,0,-1);
                guide("一句话概览",s(study,"one_line"));
                guide("课程背景",s(study,"context_summary"));
                String[] keys={"prerequisites","beginner_focus","experienced_guidance","thought_prompts","review_suggestions"};
                String[] labels={"前置知识","初学建议","进阶建议","思考问题","复习建议"};
                for(int i=0;i<keys.length;i++){
                    List<String> entries=names(study,keys[i]);
                    entries.removeIf(t->t.trim().isEmpty());
                    if(!entries.isEmpty())guide(labels[i],entries.size()==1?entries.get(0):"• "+String.join("\n• ",entries));
                }
                pages.set(DETAIL,StudyText.sections(s(study,"detailed_notes"),pages.get(TIMELINE)));
                pages.set(RECAP,StudyText.sections(s(study,"high_fidelity_text"),pages.get(TIMELINE)));
            }
        }
        private void nodes(JSONArray a,int page,int level,long parentStart){
            if(a==null||level>16)return;
            for(int i=0;i<a.length();i++){
                JSONObject n=a.optJSONObject(i);
                if(n==null)continue;
                long start=n.optDouble("start",-1)>=0?ms(n,"start"):parentStart;
                pages.get(page).add(new Line(start,ms(n,"end"),s(n,"title"),s(n,"summary"),level));
                nodes(n.optJSONArray("children"),page,level+1,start);
            }
        }
        private void guide(String title,String content){
            if(!content.isEmpty())pages.get(GUIDE).add(new Line(-1,-1,title,content,0));
        }
        boolean timed(int tab){
            List<Line> lines=pages.get(tab);
            if(tab==OUTLINE){
                for(Line line:lines)if(line.start>=0)return true;
                return false;
            }
            return !lines.isEmpty()&&lines.get(lines.size()-1).start>=0;
        }
        int initialTab(int preferred){
            if(preferred>=0&&preferred<TABS.length&&!pages.get(preferred).isEmpty())return preferred;
            for(int tab:new int[]{RECAP,DETAIL,TIMELINE,OUTLINE,CAPTIONS})if(timed(tab))return tab;
            for(int i=0;i<TABS.length;i++)if(!pages.get(i).isEmpty())return i;
            return CAPTIONS;
        }
        int at(int page,long ms){
            List<Line> lines=pages.get(page);
            if(page==OUTLINE){
                // Keep display order, including untimed children. A shared start belongs to the parent.
                int best=-1;
                for(int i=0;i<lines.size();i++){
                    Line l=lines.get(i);
                    if(l.start>=0&&l.start<=ms&&(best<0||l.start>lines.get(best).start))best=i;
                }
                return best;
            }
            int from=0,to=lines.size();
            while(from<to){
                int mid=(from+to)>>>1;
                if(lines.get(mid).start<=ms)from=mid+1;else to=mid;
            }
            return from>0&&lines.get(from-1).start>=0?from-1:-1;
        }
        long sectionEnd(int tab,int index,long duration){
            List<Line> lines=pages.get(tab);
            Line line=lines.get(index);
            long end=line.end>line.start?line.end:duration;
            for(int i=index+1;i<lines.size();i++){
                long next=lines.get(i).start;
                if(next>line.start){
                    if(end<=line.start||next<end)end=next;
                    break;
                }
            }
            return duration>0?Math.min(duration,end):end;
        }
        String subtitle(int mode,long ms){
            int index=at(0,ms);
            if(index<0)return "";
            Line line=pages.get(0).get(index);
            return ms < line.end ? line.caption(mode) : "";
        }
    }
}
