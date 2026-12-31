package dev.liuqi.coursenavigator.tv;

import java.util.List;
import org.json.JSONObject;
import static dev.liuqi.coursenavigator.tv.Courses.*;

final class LibraryTest {
    static void check(boolean ok) {
        if (!ok) throw new AssertionError();
    }
    static void invalid(Runnable op) {
        try { op.run(); throw new AssertionError("invalid path accepted"); }
        catch (IllegalArgumentException expected) { }
    }
    static JSONObject item(String id, String album, double order) {
        return new JSONObject().put("id",id).put("title",id)
            .put("revision",new String(new char[64]).replace('\0','a'))
            .put("collection_title",album).put("course_index",order)
            .put("hashes",new JSONObject().put("captions","one").put("video","two"));
    }
    private static void reading()throws Exception{
        JSONObject data=new JSONObject("{'info':{'id':'demo'},'study':{"
            +"'time_map':[{'start':1.25,'end':12.9,'title':'准备'},{'start':13.7,'end':41,'title':'拍摄'}],"
            +"'outline':[{'start':5,'title':'第一段','children':[{'title':'补充'},{'start':9,'title':'示范'}]},"
            +"{'title':'第二段','start':20}],'beginner_focus':['初学','再练'],'experienced_guidance':['进阶']}}");
        JSONObject study=data.getJSONObject("study");
        study.put("detailed_notes","00:01-00:12 准备\r\n解释原理\r\n\r\n00:13-00:41 拍摄\r\n举例。")
             .put("high_fidelity_text","[00:01-00:12] 准备\n先看镜头。\n### 怎么选光圈\n"
             +"[00:03-00:04] 引用示例，不能跳走\n再看**景深**。\n\n[00:13-00:41] 拍摄\n- 第一步\n- 第二步");
        Lesson lesson=new Lesson(data);
        check(lesson.initialTab(-1)==RECAP&&lesson.initialTab(CAPTIONS)==RECAP&&lesson.initialTab(DETAIL)==DETAIL);
        check(!lesson.timed(GUIDE)&&lesson.at(GUIDE,5000)==-1);
        check(lesson.pages.get(GUIDE).size()==2&&lesson.pages.get(GUIDE).get(0).body.contains("再练"));
        check(lesson.pages.get(GUIDE).get(1).body.equals("进阶"));
        for(int tab:new int[]{DETAIL,RECAP}){
            List<Line> entries=lesson.pages.get(tab);
            check(entries.size()==2&&entries.get(0).start==1250&&entries.get(0).end==12900);
            check(lesson.at(tab,1249)==-1&&lesson.at(tab,1250)==0&&lesson.at(tab,13699)==0);
            check(lesson.at(tab,13700)==1&&lesson.at(tab,50000)==1);
            check(lesson.sectionEnd(tab,1,40000)==40000&&lesson.sectionEnd(tab,0,40000)==12900);
        }
        String story=lesson.pages.get(RECAP).get(0).body;
        check(story.contains("### 怎么选光圈")&&story.contains("引用示例")&&story.contains("**景深**"));
        check(StudyText.preview(story).equals("先看镜头。 怎么选光圈 [00:03-00:04] 引用示例，不能跳走 再看景深。"));
        check(StudyText.preview(lesson.pages.get(RECAP).get(1).body).equals("• 第一步 • 第二步"));
        check(lesson.pages.get(DETAIL).get(0).body.equals("解释原理"));
        List<Line> outline=lesson.pages.get(OUTLINE);
        check(outline.get(1).start==5000&&outline.get(1).depth==1);
        check(lesson.at(OUTLINE,4999)==-1&&lesson.at(OUTLINE,5000)==0&&lesson.at(OUTLINE,9000)==2);
        check(lesson.at(OUTLINE,20000)==3&&lesson.sectionEnd(OUTLINE,0,22000)==9000);

        study.put("high_fidelity_text","旧版逐句稿\n[00:00-00:07] 第一句\n[00:07-00:10] 第二句");
        study.put("detailed_notes","## 说明\n这是无时间的文本。\n### 另一段\n保留内容。");
        Lesson legacy=new Lesson(data);
        check(legacy.at(RECAP,0)==1&&legacy.at(RECAP,7000)==2);
        check(legacy.pages.get(RECAP).get(2).body.equals("第二句"));
        check(!legacy.timed(DETAIL)&&legacy.at(DETAIL,65000)==-1);
        check(legacy.pages.get(DETAIL).size()==2&&legacy.pages.get(DETAIL).get(1).title.equals("另一段"));
        study.put("high_fidelity_text","[08:21-08:21] 上半句\n[08:21-08:24] 下半句");
        Lesson coincident=new Lesson(data);
        Line cue=coincident.pages.get(RECAP).get(0);
        check(coincident.pages.get(RECAP).size()==1&&cue.body.equals("上半句\n下半句")&&cue.end==504000);
        check(coincident.at(RECAP,501000)==0);
        List<Line> precise=StudyText.sections("02:43-02:55 标题\n正文",java.util.Collections.singletonList(
            new Line(164000,175800,"标题","摘要",0)));
        check(precise.get(0).start==164000&&precise.get(0).body.equals("正文"));
        study.put("high_fidelity_text","[01:03:04-01:04:30] 小节\n保留\n00:20-00:31 是文中时间\n01:04:30-01:05:00 后续\n结束");
        Lesson hours=new Lesson(data);
        check(hours.at(RECAP,3784000)==0&&hours.at(RECAP,3870000)==1);
        check(hours.pages.get(RECAP).get(0).body.contains("是文中时间"));
        study.put("high_fidelity_text","[00:59-00:02] 逆序\n00:60-01:06 错误\n[00:01-00:10 缺括号\n不是 [00:03-00:11] 标题");
        Lesson invalid=new Lesson(data);
        check(!invalid.timed(RECAP)&&invalid.pages.get(RECAP).get(0).body.contains("缺括号"));
        Lesson empty=new Lesson(new JSONObject("{'info':{}}"));
        check(empty.initialTab(12)==CAPTIONS&&!empty.timed(RECAP)&&empty.at(DETAIL,0)==-1);

        int[] starts={0,10,18};
        check(StudyText.pageAt(0,5000,25000,starts,20)==0);
        check(StudyText.pageAt(14999,5000,25000,starts,20)==0);
        check(StudyText.pageAt(15000,5000,25000,starts,20)==1);
        check(StudyText.pageAt(23000,5000,25000,starts,20)==2);
        check(StudyText.pageAt(33000,5000,25000,starts,20)==2);
        check(StudyText.pageAt(33000,1000,1000,starts,20)==0);
        check(StudyText.pageAt(33000,-1,1000,starts,20)==0);
    }
    private static void transcriptAndHeadings(){
        Line cue=new Line(1000,2000,"first","第一句",0);
        Line partial=new Line(2000,3000,"second","",0);
        Line identical=new Line(3000,4000,"AI","AI",0);
        TranscriptMode both=TranscriptMode.load(0,true);
        TranscriptMode original=both.next(),translated=original.next();
        check(both==TranscriptMode.BOTH&&translated.next()==both);
        check(TranscriptMode.load(2,false)==original&&TranscriptMode.load(2,true)==translated);
        check(TranscriptMode.load(3,true)==both);
        check(both.first(cue).equals("first")&&both.second(cue).equals("第一句"));
        check(both.second(identical).isEmpty());
        check(original.first(cue).equals("first")&&original.second(cue).isEmpty());
        check(translated.first(cue).equals("第一句")&&translated.second(cue).isEmpty());
        check(translated.missing(partial)&&translated.first(partial).equals("second"));
        check(!original.missing(partial)&&!both.missing(partial));
        check(cue.caption(3).isEmpty()&&both.second(cue).equals("第一句"));
        check(StudyText.heading("### 辨认方向").equals("辨认方向"));
        check(StudyText.heading("**准备器材**").equals("准备器材"));
        check(StudyText.heading("**单词**还有正文")==null);
        check(StudyText.heading("举个例子：").equals("举个例子："));
        check(StudyText.heading("第二步：改变位置").equals("第二步：改变位置"));
        check(StudyText.heading("第二步：放大画面，观察细节。")==null);
        check(StudyText.heading("他转身，说：")==null);
        check(StudyText.leadEnd("第一步：选择画面")==4);
        check(StudyText.leadEnd("00:10-00:28 举例")==0);
        check(StudyText.leadEnd("https://example.org")==0);
        check(StudyText.listPrefix("1. 观察光线").equals("1. "));
        check(StudyText.listPrefix("1.23 倍").isEmpty());
        check(StudyText.listPrefix("-12 摄氏度").isEmpty());
        List<Line> map=java.util.Arrays.asList(new Line(1020,5880,"开场","",0),new Line(6050,8300,"示范","",0));
        List<Line> out=StudyText.sections("## 【00:01-00:05】 **开场**\n**重点**\n[00:03-00:04] 引用示例\n**00:06-00:08 示范**\n最后一句。",map);
        check(out.size()==2&&out.get(0).start==1020&&out.get(1).start==6050);
        check(out.get(0).body.contains("引用示例")&&out.get(1).body.equals("最后一句。"));
        out=StudyText.sections("00:05-00:10\n没有标题的段落。",java.util.Collections.emptyList());
        check(out.size()==1&&out.get(0).start==5000&&out.get(0).body.equals("没有标题的段落。"));
    }
    public static void main(String[] args) throws Exception {
        reading();
        transcriptAndHeadings();
        LibrarySource source=new LibrarySource("smb://media.local/Media/Study/Course Navigator/", "sample","");
        check(source.inside("catalog.json").equals("Study/Course Navigator/catalog.json"));
        check(source.movie("Study/课程/片段.mp4").endsWith("片段.mp4"));
        check(LibrarySource.from(source.json()).address.equals(source.address));
        for(String path:new String[]{"../escape.mp4","a/./b.mp4","a//b.mp4","C:/videos/a.mp4","/a.mp4","a. /b.mp4","a.txt","a\\b.mp4"})
            invalid(()->source.movie(path));
        for(String url:new String[]{"https://server/share","smb://server/../bad","smb://user@server/share",
            "smb://server/Media/%2e%2e/private","smb://server/Media?data","smb://server:65536/Media"})
            invalid(()->new LibrarySource(url,"",""));
        JSONObject data=new JSONObject("{'format':1,'library':{'collection_order':['B','A']}}");
        data.put("entries",new JSONObject().put("a",item("a","A",1)).put("b",item("b","B",2))
            .put("c",item("c","B",1)).put("@library",new JSONObject()));
        List<Course> courses=parse(data);
        check(courses.size()==3&&courses.get(0).id.equals("c")&&courses.get(2).album.equals("A"));
        JSONObject lesson=new JSONObject("{'info':{'id':'c'},'video':{'share':'clip.mp4'},"
             +"'captions':{'transcript':[{'text':'One','start':1,'end':2},{'text':'Two','start':3,'end':5}]},"
             +"'translation':{'translated_transcript':[{'text':'第一句','start':1,'end':2},{'text':'错位','start':7,'end':9}]},"
             +"'study':{'outline':[{'start':0,'title':'root','children':[{'start':3,'title':'child'}]}],"
             +"'time_map':[{'start':1,'end':5,'title':'Part 1'}],'one_line':'Overview','detailed_notes':'## 标题\\n段落'}}");
        Lesson l=new Lesson(lesson);
        check(l.bilingual && l.at(0,999)==-1 && l.at(0,3000)==1);
        check(l.subtitle(0,1000).equals("One\n第一句")&&l.subtitle(2,1999).equals("第一句"));
        check(l.subtitle(0,2000).isEmpty()&&l.subtitle(0,4000).equals("Two")&&l.subtitle(3,1000).isEmpty());
        check(l.pages.get(2).get(1).depth==1&&l.pages.get(2).get(1).start==3000);
        check(l.pages.get(3).get(0).body.equals("Overview")&&l.pages.get(4).get(0).title.equals("标题"));
        check(clock(3661000).equals("1:01:01"));
        System.out.println("SMB, catalog, caption modes, styled headings, timed study, legacy notes, outline, guide and page timing passed");
    }
}
