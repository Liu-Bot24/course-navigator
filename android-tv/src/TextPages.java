package dev.liuqi.coursenavigator.tv;

import android.text.StaticLayout;
import java.util.ArrayList;

/** A page always contains entire measured lines, including the last line. */
final class TextPages {
    final StaticLayout layout;
    final int[] starts;

    TextPages(StaticLayout layout,int height) {
        this.layout=layout;
        ArrayList<Integer> pages=new ArrayList<>();
        int n=layout.getLineCount();
        for(int first=0;first<n;){
            pages.add(first);
            int next=first+1;
            while(next<n&&layout.getLineBottom(next)-layout.getLineTop(first)<=height)next++;
            first=next;
        }
        starts=new int[Math.max(1,pages.size())];
        for(int i=0;i<pages.size();i++)starts[i]=pages.get(i);
    }

    int count(){return starts.length;}
    int trackPage(int page,int total){
        if(total<=1||count()==1)return 0;
        return Math.round(page*(count()-1f)/(total-1));
    }
    int height(int page){
        int last=page+1<count()?starts[page+1]-1:layout.getLineCount()-1;
        return layout.getLineBottom(last)-layout.getLineTop(starts[page]);
    }
    void draw(Board board,int page,float x,float y){
        board.g.save();
        board.g.clipRect(x,y,x+layout.getWidth(),y+height(page));
        board.draw(layout,x,y-layout.getLineTop(starts[page]));
        board.g.restore();
    }
}
