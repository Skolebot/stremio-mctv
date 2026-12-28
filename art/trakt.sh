for u in dave davidehrlich; do curl -s -m 25 -A 'Stremio-TV/1.5.1' "https://letterboxd.com/$u/rss/" -o f.xml; python3 - <<'P'
import re
s=open('f.xml').read(); it=re.findall(r'<item>.*?</item>',s,re.S); print(len(it))
for i in it[:50]:
    d=re.search(r'<description>(.*?)</description>',i,re.S).group(1); t=re.sub(r'<img[^>]*>','IMG',d); t=re.sub(r'\s+',' ',t)
    g=re.search(r'<guid[^>]*>(.*?)</guid>',i).group(1)
    tags=re.findall(r'<(/?[a-z]+)',re.sub(r'<img[^>]*>','',d.replace('<![CDATA[','')))
    print(g[:28],'|',len(t),'|',sorted(set(tags)),'|',t[:60].replace('IMG','IMG'), '| SPOIL' if 'spoiler' in t.lower() else '')
P
done
