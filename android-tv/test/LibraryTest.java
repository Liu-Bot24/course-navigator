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
    public static void main(String[] args) throws Exception {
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
        System.out.println("SMB boundaries, catalog, bilingual alignment, timing, outline, guide and notes passed");
    }
}
