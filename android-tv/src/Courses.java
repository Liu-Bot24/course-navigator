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

    static final String[] TABS={"字幕","时间轴","大纲","导览","笔记"};
    static final String[] MODES={"双语","原文","译文","关闭"};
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
            if(study!=null){
                nodes(study.optJSONArray("time_map"),1,0);
                nodes(study.optJSONArray("outline"),2,0);
                add(3,"一句话概览",s(study,"one_line"));
                add(3,"课程背景",s(study,"context_summary"));
                String[] keys={"prerequisites","beginner_focus","experienced_guidance","thought_prompts","review_suggestions"};
                String[] labels={"前置知识","入门重点","进阶建议","思考问题","复习建议"};
                for(int i=0;i<keys.length;i++)for(String v:names(study,keys[i]))add(3,labels[i],v);
                add(4,"详细笔记",s(study,"detailed_notes"));
                add(4,"精读原文",s(study,"high_fidelity_text"));
            }
            for(int i=0;i<3;i++)pages.get(i).sort(Comparator.comparingLong(l->l.start));
        }
        void nodes(JSONArray a,int page,int level){
            if(a==null||level>16)return;
            for(int i=0;i<a.length();i++){
                JSONObject n=a.optJSONObject(i);
                if(n==null)continue;
                pages.get(page).add(new Line(ms(n,"start"),ms(n,"end"),s(n,"title"),s(n,"summary"),level));
                nodes(n.optJSONArray("children"),page,level+1);
            }
        }
        void add(int page,String title,String content){
            String next=title;
            for(String p:content.split("\\r?\\n")){
                String t=p.trim().replace("**","").replace("\u0060","");
                if(t.isEmpty())continue;
                if(t.startsWith("#")){next=t.replaceFirst("^#+\\s*","");continue;}
                pages.get(page).add(new Line(-1,-1,next,t.replaceFirst("^[-*] ","•  "),0));next="";
            }
        }
        int at(int page,long ms){
            List<Line> lines=pages.get(page);
            if(page>=3||lines.isEmpty())return -1;
            int from=0,to=lines.size();
            while(from<to){
                int mid=(from+to)>>>1;
                if(lines.get(mid).start<=ms)from=mid+1;else to=mid;
            }
            return from-1;
        }
        String subtitle(int mode,long ms){
            int index=at(0,ms);
            if(index<0)return "";
            Line line=pages.get(0).get(index);
            return ms < line.end ? line.caption(mode) : "";
        }
    }
}
