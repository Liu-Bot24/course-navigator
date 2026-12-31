package dev.liuqi.coursenavigator.tv;

import java.util.*;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import static dev.liuqi.coursenavigator.tv.Courses.*;

/** The two narrative fields use the same section ranges as the browser reader.
 * Interpretation has plain headings, recaps have bracketed headings. */
final class StudyText {
    private static final String CLOCK = "(\\d{1,3}:\\d{2}(?::\\d{2})?)";
    private static final Pattern RANGE = Pattern.compile(
        "^(\\[?)" + CLOCK + "\\s*[-–—]\\s*" + CLOCK + "(\\]?)(\\s*)(.*)$");
    private static final Pattern HEADING = Pattern.compile("^#{1,6}\\s+(.+)$");

    private static final Pattern STEP_HEADING=Pattern.compile("^第[一二三四五六七八九十百0-9]{1,4}步[：:][^，。！？；.!?;]{1,24}$");
    private static final Pattern BOLD_HEADING=Pattern.compile("^\\*\\*([^*]{1,64})\\*\\*[:：]?$");
    private static final Pattern LEADING_LABEL=Pattern.compile("^([^，。？！、,.:：!?\\s]{2,14}[：:])(?:\\s+|(?=[^\\d\\s/]))");
    private static final Pattern LIST_PREFIX=Pattern.compile("^((?:[-*•]|\\d{1,3}[.、)）])\\s+)(.+)$");

    static String heading(String part){
        Matcher mark=HEADING.matcher(part);
        if(mark.matches())return mark.group(1);
        if(BOLD_HEADING.matcher(part).matches())return part.replace("**","");
        if(STEP_HEADING.matcher(part).matches())return part;
        if(part.length()>=3&&part.length()<=17&&part.endsWith("：")
                &&part.indexOf('，')<0&&part.indexOf('。')<0)return part;
        return null;
    }
    static int leadEnd(String part){
        if(part.startsWith("**"))return 0;
        Matcher label=LEADING_LABEL.matcher(part);
        return label.find()?label.end(1):0;
    }

    static String listPrefix(String part){
        Matcher prefix=LIST_PREFIX.matcher(part);
        return prefix.matches()?prefix.group(1):"";
    }
    private static long parseClock(String s) {
        long seconds = 0;
        String[] fields = s.split(":");
        for (int i=0; i<fields.length; i++) {
            int value = Integer.parseInt(fields[i]);
            if (i>0 && value>59) return -1;
            seconds = seconds*60 + value;
        }
        return seconds*1000;
    }

    private static Line header(String text) {
        Matcher marked = HEADING.matcher(text);
        if(marked.matches())text=marked.group(1).trim();
        if(text.length()>4 && text.startsWith("**") && text.endsWith("**"))
            text=text.substring(2,text.length()-2).trim();
        if(text.startsWith("【")&&text.contains("】"))
            text="["+text.substring(1).replaceFirst("】","]");
        Matcher m = RANGE.matcher(text);
        if (!m.matches() || m.group(1).isEmpty()!=m.group(4).isEmpty()
                || (m.group(1).isEmpty() && m.group(5).isEmpty() && !m.group(6).isEmpty())) return null;
        long start = parseClock(m.group(2)), end = parseClock(m.group(3));
        if (start<0 || end<start) return null;
        return new Line(start, end, m.group(6).trim(), "", 0);
    }

    static List<Line> sections(String text, List<Line> timeMap) {
        List<Line> sections = new ArrayList<>();
        if (text.trim().isEmpty()) return sections;
        String[] lines = text.split("\\r?\\n");
        Map<Integer,Line> candidates = new LinkedHashMap<>(), exact = new LinkedHashMap<>();
        for (int i=0; i<lines.length; i++) {
            Line h = header(lines[i].trim());
            if (h==null) continue;
            candidates.put(i, h);
            if (exact.size()>=timeMap.size()) continue;
            Line block = timeMap.get(exact.size());
            // Printed timestamps discard fractions. Rounding a time like 163.9999 s
            // to milliseconds can move the map to 164000 while the heading still reads 02:43.
            if (block.start>=h.start && block.start-h.start<=1000
                    && block.end>=h.end && block.end-h.end<=1000
                    && block.title.replace("**","").equals(h.title.replace("**",""))) exact.put(i,block);
        }

        // A quoted timestamp at the beginning of a paragraph is still prose.
        // Prefer a complete ordered match, including sub-second seek positions.
        boolean matched = !exact.isEmpty() && exact.size()==timeMap.size();
        Map<Integer,Line> headers = matched ? exact : candidates;
        long start=-1, end=-1;
        String title="";
        StringBuilder body = new StringBuilder();
        for (int i=0; i<lines.length; i++) {
            String raw=lines[i].trim();
            Line h=headers.get(i);
            Matcher heading=HEADING.matcher(raw);
            if (h!=null && h.start>=start) {
                append(sections,start,end,title,body);
                start=h.start; end=h.end; title=h.title;
            } else if (start<0 && heading.matches()) {
                // Legacy free-form notes are readable, never assigned guessed timestamps.
                append(sections,start,end,title,body);
                title=heading.group(1);
            } else if (!raw.isEmpty()) {
                if (body.length()>0) body.append('\n');
                body.append(raw);
            }
        }
        append(sections,start,end,title,body);
        // Older recaps sometimes consist entirely of timestamped sentences, without
        // a title/body distinction. Preserve each cue and its original timing.
        if (!matched && !headers.isEmpty()) {
            boolean sentences=true;
            for(Line line:sections)if(line.start>=0&&!line.body.isEmpty()){sentences=false;break;}
            if(sentences){
                List<Line> cues=new ArrayList<>();
                for(Line line:sections){
                    if(line.start<0){cues.add(line);continue;}
                    Line last=cues.isEmpty()?null:cues.get(cues.size()-1);
                    // Two sentences can start in the same displayed second. Keep both
                    // visible rather than immediately advancing past a zero-length cue.
                    if(last!=null&&last.start==line.start){
                        cues.set(cues.size()-1,new Line(line.start,Math.max(last.end,line.end),
                            "",last.body+"\n"+line.title,0));
                    }else cues.add(new Line(line.start,line.end,"",line.title,0));
                }
                return cues;
            }
        }
        return sections;
    }

    private static void append(List<Line> out,long start,long end,String title,StringBuilder body) {
        if (start>=0 || !title.isEmpty() || body.length()>0)
            out.add(new Line(start,end,title,body.toString(),0));
        body.setLength(0);
    }

    /** Only section boundaries are authoritative. Pages within a section
     * advance with playback; explicit jumps always use the real section start. */
    static int pageAt(long position,long start,long end,int[] firstLines,int lineCount) {
        if (firstLines.length<=1 || start<0 || end<=start || position<=start) return 0;
        if (position>=end) return firstLines.length-1;
        int line=(int)((position-start)*(double)lineCount/(end-start));
        int index=Arrays.binarySearch(firstLines,line);
        return index>=0?index:-index-2;
    }

    static String preview(String body) {
        return body.replaceAll("(?m)^#{1,6}\\s+","")
            .replaceAll("(?m)^[-*]\\s+","• ").replace("**","").replace('\n',' ');
    }
}
