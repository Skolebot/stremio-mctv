#!/usr/bin/env python3
"""Made-up films and shows, served like Stremio add-ons do. Several add-ons: a good one, a slow one, a broken one, one that never answers."""
import json, os, random, re, sys, time, datetime, threading, hashlib
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from urllib.parse import unquote, urlsplit, parse_qs
HOST = os.environ.get('LAB_HOST', 'films.lab:7001'); BASE = f'http://{HOST}'
HERE = os.path.dirname(os.path.abspath(__file__)); R = random.Random(7)
A = "Harbor Salt Low Paper Midnight Cold Glass Second Amber North Static Long Iron Quiet Hollow Winter Copper Silver Velvet Broken Golden Distant Hidden Burning Silent Little Blue Crimson Last First".split()
B = "Nine Road Orbit Foxes Ferry Kitchen Weather Lighthouse Line Garden Tide Signal River House Empire Station Letters Bridge Parade Summer Kingdom Theory Machine Lantern Valley Archive Coast Hour Season Door".split()
G = "Action Adventure Animation Comedy Crime Documentary Drama Family Fantasy Mystery Romance Science_Fiction Thriller".replace('_', ' ').split(' ')
G = ["Action", "Adventure", "Animation", "Comedy", "Crime", "Documentary", "Drama", "Family", "Fantasy", "Mystery", "Romance", "Science Fiction", "Thriller"]
P = "Ada Holm,Jonas Rey,Mira Falk,Ida Sund,Theo Lind,Vera Kant,Otto Brandt,Lea Morel,Nils Aagaard,Sana Iqbal,Pablo Ruiz,June Park".split(',')
D = ["A night pilot finds a ship that left the harbor thirty years ago, still running, with its lights on.", "Two rival mapmakers cross the last unmapped desert with one camel and no agreement about where north is.", "The cleaning crew of a retired space station discovers that someone never went home.", "A boy folds a fox a day. One morning they are gone, and there are tracks in the snow.", "Every passenger on the last boat is there for the same reason. None of them will say it."]
now = datetime.datetime.now(datetime.timezone.utc)
def iso(d): return d.strftime('%Y-%m-%dT%H:%M:%S.000Z')
films, shows = [], []
names = [f'{a} {b}' for a in A for b in B]; R.shuffle(names)
names[3] = "The Extraordinarily Long and Winding Title of a Film That Nobody Ever Managed to Say in One Breath: Part Two"
names[5] = "Æblegrød & Ørreder på Åen – Sommeren ’89"
names[7] = "夜の港"
def art(kind, i): return f'{BASE}/art/{kind}{i % 12}.jpg?n={i}'
for i in range(160):
    show = i % 3 == 2; mid = f'tt{9000000 + i}'
    g = R.sample(G, 3)
    m = dict(id=mid, type='series' if show else 'movie', name=names[i], poster=art('p', i), background=art('b', i), description=R.choice(D) + ' ' + R.choice(D), releaseInfo=(f'{2010 + i % 16}–' if show and i % 2 else str(1970 + i % 57)), imdbRating=f'{R.uniform(4.5, 9.4):.1f}', runtime=f'{R.randint(22, 175)} min', genres=g, posterShape='poster',
             links=[dict(name=x, category='Genres', url=f'stremio:///discover/{x}') for x in g] + [dict(name=x, category='Cast', url=f'stremio:///search?search={x}') for x in R.sample(P, 5)] + [dict(name=R.choice(P), category='Directors', url='stremio:///search?search=x')],
             released=iso(now - datetime.timedelta(days=30 * i)))
    m['cast'] = [l['name'] for l in m['links'] if l['category'] == 'Cast']; m['director'] = [l['name'] for l in m['links'] if l['category'] == 'Directors']
    if i % 4 == 0: m['logo'] = f'{BASE}/logo/{i}.png'
    if i % 5 != 4: m['trailerStreams'] = [dict(title='Trailer', url=f'{BASE}/media/trailer.mp4')]
    if i % 11 == 10: del m['poster']
    if i % 13 == 12: del m['background']
    if i % 17 == 16: m['description'] = ''
    if show:
        vs = []
        seasons = 1 + i % 5
        for se in range(0 if i % 7 == 2 else 1, seasons + 1):
            for ep in range(1, (3 if se == 0 else 8 + i % 9) + 1):
                last = se == seasons
                d = now + datetime.timedelta(days=(ep - 6) * 7) if last else now - datetime.timedelta(days=(seasons - se) * 365 - ep * 7)
                vs.append(dict(id=f'{mid}:{se}:{ep}', title=R.choice(["Fog", "The First Crossing", "A Seat by the Window", "What the Captain Said", "Low Water", "The Other Passenger", "Lanterns", "Return", "A Rather Long Episode Name That Will Not Fit on One Line at All"]), season=se, episode=ep, released=iso(d), thumbnail=f'{BASE}/art/b{(i + ep) % 12}.jpg?e={i}.{se}.{ep}', overview=R.choice(D)))
        m['videos'] = vs
    (shows if show else films).append(m)
byid = {m['id']: m for m in films + shows}
def small(m): return {k: v for k, v in m.items() if k != 'videos'}
CH = [('Arena Sport 1','s'),('Arena Sport 2','s'),('Pitch Live','s'),('North One','n'),('Harbor News','n'),('Velvet Cinema','m'),('Little Fox','k'),('Atlas','d'),('Court & Course','s'),('Wheel TV','s'),('Tonight','n'),('Channel Sixteen','m'),('Kitchen Table','d'),('Copper Music','k')] + [(f'Local {i}', 'nmkd'[i % 4]) for i in range(1, 30)]
SH = dict(s=[('Football: Northport – Saltholm','Football',120),('Handball: Vester – Holm','Handball',90),('Tennis: Open Final','Tennis',150),('Matchday Studio','Sports',30),('Cycling: Stage 4','Cycling',180),('Ice Hockey: Foxes – Bears','Hockey',135),('Golf: The Coast Masters','Golf',210)], n=[('Morning Report','News',60),('The Hour','News',60),('Weather','News',15),('World Tonight','News',45)], m=[('Midnight Ferry','Movies',115),('Copper Road','Movies',95),('The Last Lantern','Movies',130)], k=[('Fox & Friends of the Forest','Kids',20),('Number Garden','Kids',25),('Songs','Kids',30)], d=[('Deep Coast','Documentary',50),('How Bridges Stand','Documentary',55),('One Pan','Food',30)])
FANS = dict(maya='Maya Lund', jonas='Jonas', freja='Freja Holst', emil='Emil', alma='Alma', alex='Alex', robin='Robin')
def fan(u): return dict(username=u, private=u == 'freja', name=FANS[u], vip=False, ids=dict(slug=u, trakt=1), images=dict(avatar=dict(full=f"{BASE}/art/p{len(FANS[u])}.jpg")) if u != 'jonas' else None)
def rated(u, pool):
    q = random.Random(u + pool[0]['id'][:3] + str(len(pool))); some = q.sample(pool[:40], 14); t = datetime.datetime.now(datetime.timezone.utc)
    return [(x, q.choice((6, 7, 8, 8, 9, 9, 10, 10)), iso(t - datetime.timedelta(days=q.randrange(1, 200)))) for x in some]
REV=['Watched it twice in one week. The ending on the ice still gets me, and nobody films a <i>quiet</i> kitchen like this.</p><p>Bring a coat.','Fine.','<em>This review may contain spoilers.</em></p><p>The captain was the brother all along.','The first hour is a masterclass in saying nothing. '*14+'</p><p>'+'Then the boat arrives &amp; everything you thought you knew about the harbor turns out to be somebody else&#039;s memory. '*9]
def feed(u):
    items = ''.join(f"<item><title>{x['name']}, {x['releaseInfo'][:4]} - ★★★★</title><link>https://letterboxd.com/{u}/film/x/</link><guid isPermaLink=\"false\">letterboxd-review-1</guid><pubDate>Sat, 5 Dec 2026 10:00:00 +1300</pubDate><letterboxd:watchedDate>{w[:10]}</letterboxd:watchedDate><letterboxd:rewatch>No</letterboxd:rewatch><letterboxd:filmTitle>{x['name'].replace('&', '&amp;')}</letterboxd:filmTitle><letterboxd:filmYear>{x['releaseInfo'][:4]}</letterboxd:filmYear><letterboxd:memberRating>{r / 2}</letterboxd:memberRating><letterboxd:memberLike>No</letterboxd:memberLike><tmdb:movieId>{int(x['id'][2:])}</tmdb:movieId><description><![CDATA[ <p><img src=\"x\"/></p> <p>{REV[(int(x['id'][2:]) + len(u)) % 4]}</p> ]]></description><dc:creator>{FANS[u]}</dc:creator></item>" for x, r, w in rated(u, films))
    return f'<?xml version="1.0" encoding="utf-8"?><rss version="2.0" xmlns:letterboxd="https://letterboxd.com" xmlns:tmdb="https://themoviedb.org" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>Letterboxd - {FANS[u]}</title><link>https://letterboxd.com/{u}/</link>{items}</channel></rss>'
def iptv():
    own = dict((n, 20 + k) for k, n in enumerate(('US| ESPN 4K', 'UK: BBC One HD', 'IT: Rai 1 ᴴᴰ', 'UK: Sky Sports F1 FHD (backup)', 'DK - DR1 HD')))
    names = ['##### ITALY #####'] + [f'IT: {n}' for n in ('Rai 1 ᴴᴰ', 'Rai 1 ᴿᴬᵂ', 'Rai 2 HD', 'Rai 3', 'Canale 5 ᶠᴴᴰ', 'Italia 1', 'Rete 4', 'La7', 'TV8', 'Nove', 'Rai News 24', 'Rai Storia', 'Sky TG24', 'Sky Cinema Uno 4K', 'Real Time', 'DMAX', 'Rai Gulp', 'Boing', 'Cartoonito', 'Sky Sport Uno', 'Rai Sport ᵁᴴᴰ')]
    names += ['▬▬ UK ▬▬'] + [f'UK: {n}' for n in ('BBC One HD', 'BBC One SD', 'BBC Two', 'ITV 1', 'Channel 4', 'Film4', '4Music', 'Sky Sports F1 FHD (backup)', 'Sky Sports F1 4K', 'Sky Sports Main Event', 'Sky News', 'Dave', 'E4', 'Sky Arts', 'The Extraordinarily Long Channel Name of the Midlands and the North West Region Extra HD', 'CBeebies', 'Quest', 'Yesterday', 'Gold', 'Comedy Central', 'TNT Sports 1', 'TNT Sports 2')]
    names += ['=== SPORTS ===', 'AT&T: SportsNet', 'US| ESPN 4K', 'US| ESPN 2 HD', 'US| FOX Sports 1', 'US| NBA TV', 'US| NFL Network', 'DK - TV2 Sport ᴿᴬᵂ', 'Eurosport 1 HD', 'Eurosport 2 HD', 'CSI: Miami', '----------']
    names += [f'DK - {n}' for n in ('DR1 HD', 'DR2', 'TV2', 'TV2 Charlie', 'TV2 Echo', 'TV3', 'Kanal 4', 'Kanal 5', '6\'eren', 'TV2 Fri', 'DR Ramasjang', 'TV2 News [H265]')]
    for head, code, many in (('★ FRANCE ★', 'FR', 18), ('## GERMANY ##', 'DE', 22), ('=== SPAIN ===', 'ES', 14)):
        names += [head] + [f'|{code}| {n} {k}' for k in range(1, many + 1) for n in [dict(FR='Télé', DE='Sender', ES='Canal')[code]]]
    names += ['|||| 24/7 MOVIES ||||'] + [f'24/7: Cinema {k}' for k in range(1, 20)] + ['## KIDS ##', 'Disney Channel', 'Nick Jr']
    return [dict(id=f'iptv:{i}', type='tv', name=n, posterShape='square', logo=f'{BASE}/logo/{own.get(n, 999)}.png') for i, n in enumerate(names)]
def tvmeta(i, day=None):
    n, k = CH[i]; m = dict(id=f'lab:c{i}', type='tv', name=n, posterShape='square', behaviorHints=dict(isLive=True, hasScheduledVideos=True), genres=[dict(s='Sports', n='News', m='Movies', k='Kids', d='Documentary')[k]], description='A made-up channel.')
    if i % 3 != 2: m['logo'] = f'{BASE}/logo/{i + 1}.png'
    if day:
        r = random.Random(i); t = datetime.datetime(2026, 12, 20, tzinfo=datetime.timezone.utc) + datetime.timedelta(minutes=r.randrange(0, 60, 5)); vs = []; a = datetime.datetime.fromisoformat(day + 'T00:00:00+00:00'); b = a + datetime.timedelta(days=1)
        while t < b:
            title, g, long = r.choice(SH[k]); e = t + datetime.timedelta(minutes=long)
            if e > a: vs.append(dict(id=f'{m["id"]}:epg:{iso(t)}', title=title, startTime=iso(t), endTime=iso(e), released=iso(t), genres=[g], overview=D[len(title) % 5], **(dict(thumbnail=f'{BASE}/art/b{(i + len(title)) % 12}.jpg?tv={title[:4]}{i}') if k in 'sm' else {})))
            t = e + datetime.timedelta(minutes=r.choice([0, 0, 0, 10]))
        m['videos'] = vs
    return m
LOG = open(os.path.join(HERE, 'requests.log'), 'a', buffering=1, encoding='utf-8')
def manifest(kind):
    g = dict(name='genre', options=G, isRequired=False); s = dict(name='search', isRequired=False); sk = dict(name='skip', isRequired=False)
    base = dict(id=f'lab.{kind}', version='1.0.0', name={'films': 'Harbor', 'slow': 'Tides (slow)', 'broken': 'Rust (broken)', 'silent': 'Fog (silent)', 'subs': 'Lanterns', 'many': 'Many', 'tv': 'Aerial', 'plaintv': 'Rooftop', 'iptv': 'Cable Box'}[kind], description='Film pages and pictures for everything in the catalogue.', types=['movie', 'series'], idPrefixes=['tt'], logo=f'{BASE}/logo/1.png', behaviorHints={})
    if kind == 'tv': return dict(base, types=['tv'], idPrefixes=['lab:'], resources=['catalog', 'meta', 'stream'], catalogs=[dict(type='tv', id='channels', name='Channels', extra=[sk, dict(name='date')])], behaviorHints=dict(epgProvider=True))
    if kind == 'plaintv': return dict(base, types=['tv'], idPrefixes=['lab:'], resources=['catalog', 'meta', 'stream'], catalogs=[dict(type='tv', id='list', name='Channels', extra=[dict(name='genre', options=['News', 'Sports', 'Movies'])])])
    if kind == 'iptv': return dict(base, types=['tv'], idPrefixes=['iptv:'], resources=['catalog', 'meta', 'stream'], catalogs=[dict(type='tv', id='all', name='Channels', extra=[])])
    if kind == 'subs': return dict(base, id='org.stremio.opensubtitlesv3', resources=['subtitles'], catalogs=[])
    if kind == 'films':
        return dict(base, resources=['catalog', 'meta', 'stream'], catalogs=[dict(type='movie', id='top', name='Popular', extra=[g, s, sk]), dict(type='series', id='top', name='Popular', extra=[g, s, sk]), dict(type='movie', id='year', name='New', extra=[dict(name='genre', options=[str(y) for y in range(2026, 1970, -1)], isRequired=False), sk]), dict(type='series', id='year', name='New', extra=[sk]), dict(type='movie', id='imdbRating', name='Featured', extra=[g, sk]), dict(type='series', id='imdbRating', name='Featured', extra=[g, sk]),
            dict(type='series', id='last-videos', name='last-videos', extra=[dict(name='lastVideosIds', isRequired=True, optionsLimit=100)]), dict(type='series', id='calendar-videos', name='calendar-videos', extra=[dict(name='calendarVideosIds', isRequired=True, optionsLimit=100)])])
    if kind == 'many':
        return dict(base, resources=['catalog'], catalogs=[dict(type='movie' if i % 2 else 'series', id=f'c{i}', name=f'Collection {i}', extra=[sk]) for i in range(40)])
    return dict(base, resources=['catalog', 'stream'], catalogs=[dict(type='movie', id=kind, name=kind.title() + ' row', extra=[sk])])
FMT = [
 ("4K 〈Remux〉★★★★★", "✎  {t}  \n▣  HEVC  ✦  DV · HDR10+  ♬  Atmos · TrueHD  ♯ 7.1\n◈ 48.2 GB · 61 ᴹᵇᵖˢ\n⛊ [TB] Torrentio · FraMeSToR\n✓ ᴇɴ » ʙᴇsᴛ ʀᴇʟᴇᴀsᴇ", '/media/film.mkv'),
 ("4K 〈Web-dl〉★★★★☆", "✎  {t}  \n▣  HEVC  ✦  DV · HDR10  ♬  Atmos · DD+  ♯ 5.1\n◈ 14.7 GB · 24 ᴹᵇᵖˢ\n⛉ [TB] Comet · FLUX\n✓ ᴇɴ · ᴅᴜᴏ", '/media/film.mkv'),
 ("1080p 〈Web-dl〉★★★☆☆", "✎  {t}  \n▣  AVC  ♬  AAC  ♯ 2.0\n◈ 801.2 MB · 4.7 ᴹᵇᵖˢ\n⛉ [TB] MediaFusion · SubsPlease\n✓ ᴊᴀ", '/media/wide.mp4'),
 ("1080p 〈Bluray〉★★★★☆", "✎  {t}  \n▣  HEVC  ♬  DTS-HD MA  ♯ 5.1\n◈ 3.4 GB · 18 ᴹᵇᵖˢ\n⛉ [TB] SeaDex · X\n✓ ᴇɴ", '/media/old.mp4'),
 ("720p 〈Hdtv〉★☆☆☆☆", "✎  {t}  \n▣  AVC  ♬  DD\n◈ 640 MB\n⛉ [TB] Knaben\n✓ ᴇɴ", '/media/missing.mp4'),
]
def where(fl): return 'https://' + BASE.split('/')[2].split(':')[0].replace('127.0.0.1', 'films.test') + ':7443' if 'tls' in fl else BASE.replace('127.0.0.1', 'films.test') if 'remote' in fl else BASE

def flags():
    try: return open(HERE + '/flags').read().split()
    except OSError: return []
class H(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def log_message(self, *a): pass
    def send(self, body, kind='application/json', code=200, head={}):
        if isinstance(body, (dict, list)): body = json.dumps(body).encode()
        self.send_response(code); self.send_header('Content-Type', kind); self.send_header('Content-Length', str(len(body))); self.send_header('Access-Control-Allow-Origin', '*')
        for k, v in head.items(): self.send_header(k, v)
        self.end_headers()
        if self.command != 'HEAD': self.wfile.write(body)
    def do_HEAD(self): self.do_GET()
    def do_GET(self):
        t = time.time(); u = urlsplit(self.path); path = unquote(u.path)
        try: self.answer(path, parse_qs(u.query))
        except (BrokenPipeError, ConnectionResetError): pass
        finally: LOG.write(f'{time.time():.3f} {(time.time() - t) * 1000:.0f}ms {self.command} {self.path[:200]} {self.headers.get("Range", "")}\n')
    def answer(self, path, q):
        lag = float(os.environ.get('LAB_LAG', '0.05'))
        if path.startswith('/art/'):
            time.sleep(lag); f = HERE + '/art/' + os.path.basename(path); return self.send(open(f, 'rb').read(), 'image/jpeg', head={'Cache-Control': 'max-age=86400'})
        if path.startswith('/iptv/') and not path.endswith('manifest.json'):
            time.sleep(.4); all = iptv()
            if 'iptvdead' in flags(): return self.send(b'', code=502)
            if '/catalog/' in path: return self.send({'metas': [] if 'iptvempty' in flags() else all})
            if '/meta/' in path: return self.send({'meta': all[int(path.rsplit(':', 1)[1][:-5])]})
            return self.send({'streams': [dict(name='Live 4K', description='2160p', url=f'{BASE}/media/trailer.mp4?first')] + [dict(name='Live', description='1080p', url=f'{BASE}/media/wide.mp4')]})
        if path.startswith(('/tv/', '/plaintv/')) and not path.endswith('manifest.json'):
            x = re.match(r'/(tv|plaintv)/(\w+)/tv/([^/]+?)(?:/(.*))?\.json$', path); ex = dict(p.split('=', 1) for p in (x[4] or '').split('&') if p); time.sleep(.4)
            if 'tvdead' in flags(): return self.send(b'', code=502)
            if x[2] == 'catalog':
                sk = int(ex.get('skip', 0)); some = [i for i in range(len(CH)) if ex.get('genre', '') in ('', dict(s='Sports', n='News', m='Movies', k='Kids', d='Documentary')[CH[i][1]])]
                return self.send({'metasDetailed' if 'date' in ex else 'metas': [tvmeta(i, ex.get('date')) for i in (some[sk:sk + 20] if x[1] == 'tv' else some)]})
            if x[2] == 'meta': return self.send({'meta': tvmeta(int(x[3][5:]), iso(datetime.datetime.now(datetime.timezone.utc))[:10])})
            return self.send({'streams': [dict(name='Live 4K', description='2160p', url=f'{BASE}/media/trailer.mp4?first')] + [dict(name='Live', description='1080p', url=f'{BASE}/media/wide.mp4')]})
        if path.endswith('/feed.json'): return self.send([dict(id=m['id'], name=m['name'], type=m['type'], poster=m.get('poster'), imdbRating=m['imdbRating'], popularity=1000 - i, releaseInfo=m['releaseInfo']) for i, m in enumerate(films + shows)])
        if path.startswith('/wiki/'):
            q_ = parse_qs(urlsplit(self.path).query).get('q', [''])[0].lower(); time.sleep(.2)
            return self.send({'pages': [dict(id=i, key=n.replace(' ', '_'), title=n, description=('Danish actress', 'Swedish actor', 'Norwegian actress and film director')[i % 3], thumbnail=dict(url=f'{BASE}/art/p{i % 12}.jpg') if i % 2 else None) for i, n in enumerate(P) if n.lower().startswith(q_) or any(w.startswith(q_) for w in n.lower().split())][:8]})
        m = re.match(r'/lbx/(\w+)/rss/?$', path)
        if m:
            if m[1] not in FANS: return self.send(b'no', 'text/html', 404)
            return self.send(feed(m[1]).encode(), 'application/rss+xml')
        m = re.match(r'/trakt/users/(\w+)(/.*)?$', path)
        if m:
            u_, rest_ = m[1], (m[2] or '').strip('/')
            if self.headers.get('trakt-api-key') != 'lab': return self.send({}, code=403)
            if u_ not in FANS: return self.send({}, code=404)
            if rest_ == '': return self.send(fan(u_))
            if rest_ == 'following': return self.send([dict(followed_at='2025-01-01T00:00:00.000Z', user=fan(x)) for x in ('maya', 'jonas', 'freja')])
            kind_ = 'movie' if rest_.endswith('movies') else 'show'
            return self.send([dict(rated_at=w, rating=r_, type=kind_, **{kind_: dict(title=t['name'], year=int(t['releaseInfo'][:4]), ids=dict(trakt=1, slug='x', imdb=t['id'], tmdb=5))}) for t, r_, w in rated(u_, films if kind_ == 'movie' else shows)])
        m = re.match(r'/cine/catalog/movie/top/search=(.*)\.json$', path)
        if m:
            q_ = unquote(m[1]).lower(); return self.send({'metas': [small(x) for x in films if q_ in x['name'].lower()][:20]})
        if path.startswith('/logo/'):
            time.sleep(lag); i = int(re.sub(r'\D', '', path) or 1); return self.send(logo(i), 'image/png')
        if path == '/media/cut.mkv': return self.media(HERE + '/media/long.mkv', .5)
        if path.startswith('/media/'): time.sleep(next((int(x[8:]) for x in flags() if x.startswith('medialag')), 0) / 1000)
        if path.startswith('/media/hang'): time.sleep(90); return self.send(b'', code=504)
        if path.startswith('/resolve/'):
            # Like Torrentio's and AIOStreams': every time asked, it asks the debrid service anew, and sends you on.
            open(HERE + '/asked', 'a').write(f"resolve {self.headers.get('Range')} {self.headers.get('User-Agent')}\n"); time.sleep(.6)
            now = next((x[5:] for x in flags() if x.startswith('stamp')), ''); self.send_response(302); self.send_header('Location', where(flags()) + path[8:] + (re.sub(r'([?&]s=)[^&]*', lambda m: m.group(1) + now, '?' + self.path.split('?', 1)[1]) if '?' in self.path else '')); self.send_header('Content-Length', '0'); self.end_headers(); return
        if path.startswith('/media/') and path[-3:] in ('mkv', 'mp4', '3u8', '.ts'):
            if 'resolve' in flags(): open(HERE + '/asked', 'a').write(f"  media {self.headers.get('Range')}\n")
            fl = flags(); stamp = next((x[5:] for x in fl if x.startswith('stamp')), '')
            if 's' in q and q['s'][0] != stamp: return self.send(b'link expired', 'text/plain', 403)
            if 'headers' in fl:
                ok = self.headers.get('Referer') == 'https://a.example/watch?x=1&y=2' and 'like Gecko) Chrome/140' in self.headers.get('User-Agent', '')
                open(HERE + '/asked', 'a').write(f"{ok} {self.path} {self.headers.get('Range')} {self.headers.get('User-Agent')} {self.headers.get('Referer')}\n")
                if not ok: return self.send(b'no', 'text/plain', 403)
            if 'busy' in fl: return self.send(b'too many', 'text/plain', 429)
            r = re.match(r'bytes=(\d+)', self.headers.get('Range', ''))
            if 'headonly' in fl and r and int(r.group(1)) > 3000000 and '/film.mkv' not in path: return self.send(b'no more', 'text/plain', 404)
        if path.startswith('/media/'): return self.media(HERE + path)
        m = re.match(r'^/(films|slow|broken|silent|subs|many|tv|plaintv|iptv)/(.*)$', path)
        if not m: return self.send(b'nothing here', 'text/plain', 404)
        kind, rest = m.groups()
        if rest == 'manifest.json': return self.send(manifest(kind))
        if kind == 'broken': time.sleep(.2); return self.send(b'Bad Gateway', 'text/plain', 502)
        if kind == 'silent': time.sleep(600); return
        if kind == 'slow': time.sleep(4)
        time.sleep(lag)
        c = re.match(r'^(catalog|meta|stream|subtitles)/([^/]+)/([^/]+?)(?:/(.*))?\.json$', rest)
        if not c: return self.send({'err': 'what?'}, code=404)
        what, typ, cid, extra = c.groups(); ex = {k: v[0] for k, v in parse_qs(extra or '').items()}
        if what == 'meta':
            it = byid.get(cid); return self.send({'meta': it}) if it else self.send({'meta': None}, code=404)
        if what == 'subtitles': return self.send({'subtitles': [dict(id=str(i), lang=l, url=f'{BASE}/media/{l}.srt') for i, l in enumerate(('eng', 'dan', 'eng'))]})
        if what == 'stream':
            mid = cid.split(':')[0]; it = byid.get(mid)
            if not it: return self.send({'streams': []})
            if kind == 'slow': return self.send({'streams': [dict(name='Tides 1080p', title='from the slow one', url=f'{BASE}/media/wide.mp4')]})
            t = it['name'][:25] + ('  s₀₁·ᴇ₀₂' if ':' in cid else '')
            fl = flags(); first = '/media/long.mkv' if 'long' in fl else '/media/trailer.mp4' if 'message' in fl else '/media/cut.mkv' if 'cut' in fl else None
            dead = next((int(x[4:]) for x in fl if x.startswith('dead')), 0); hang = 'hang' in fl
            tail = '' if 'samelink' in fl else '?v=' + cid
            stamp = next((x[5:] for x in fl if x.startswith('stamp')), '')
            if stamp: tail += ('&' if tail else '?') + 's=' + stamp
            if 'longlink' in fl: tail += ('&' if tail else '?') + 'key=' + 'k' * 3000
            out = [dict(name=n, description=d.format(t=t), url=where(fl) + ('/resolve' if 'resolve' in fl else '') + ((f'/media/missing{k}.mp4' if 'samedead' not in fl else '/media/missing.mp4') if k < dead else '/media/hang.mp4' if hang and k == 0 else first if first and k == 0 else '/media/long.mkv' if 'alllong' in fl else '/media/hls/film.m3u8' if 'hls' in fl else f) + tail, behaviorHints=dict(bingeGroup=f'lab|{k}', filename=f'{it["name"][:40]}.mkv', videoSize=10 ** 9) | ({'proxyHeaders': {'request': {'Referer': 'https://a.example/watch?x=1&y=2', 'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140 Safari/537.36'}}} if 'headers' in fl else {})) for k, (n, d, f) in enumerate(FMT)]
            out.append(dict(name='[❌] AIOStreams | lab', description='Failed to get Proxy public IP after 3 attempts: fetch failed', externalUrl='https://example.com'))
            return self.send({'streams': out})
        pool = shows if typ == 'series' else films
        if cid in ('calendar-videos', 'last-videos'):
            ids = (ex.get('calendarVideosIds') or ex.get('lastVideosIds') or '').split(',')
            return self.send({'metasDetailed': [byid[i] for i in ids if i in byid]})
        if 'search' in ex: pool = [m for m in pool if ex['search'].lower() in m['name'].lower() or ex['search'] in m.get('cast', [])]
        if ex.get('genre') in G: pool = [m for m in pool if ex['genre'] in m['genres']]
        if cid == 'year': pool = pool[::-1]
        if cid == 'imdbRating': pool = sorted(pool, key=lambda m: -float(m['imdbRating']))
        if cid.startswith('c'): k = int(re.sub(r'\D', '', cid) or 0) * 5; pool = pool[k % len(pool):] + pool[:k % len(pool)]
        s = int(ex.get('skip', 0)); return self.send({'metas': [small(m) for m in pool[s:s + 50]]})
    def media(self, f, only=1):
        if not os.path.isfile(f): return self.send(b'no such file', 'text/plain', 404)
        n = os.path.getsize(f); a, b = 0, n - 1; r = re.match(r'bytes=(\d*)-(\d*)', self.headers.get('Range', ''))
        # What a download meets (flags: dripKB each second, capKB per connection, norange, gone, page)
        fl = flags() if self.headers.get('User-Agent', '').startswith('Stremio-Native/1') else ''
        num = lambda w: next((int(x[len(w):]) for x in str(fl).replace("'", ' ').replace(',', ' ').split() if re.fullmatch(w + r'\d+', x)), 0)
        drip, cap = num('drip') * 1000, num('cap') * 1000
        if 'norange' in str(fl): r = None
        if 'gone' in str(fl): return self.send(b'gone', 'text/plain', 404)
        if 'page' in str(fl): return self.send(b'<html>Sign in</html>', 'text/html')
        kind = {'mp4': 'video/mp4', 'mkv': 'video/x-matroska', 'srt': 'application/x-subrip'}.get(f.rsplit('.', 1)[-1], 'application/octet-stream')
        if r:
            a = int(r.group(1) or max(0, n - int(r.group(2) or 0))); b = min(n - 1, int(r.group(2))) if r.group(1) and r.group(2) else n - 1
            if a >= n: return self.send(b'', kind, 416, {'Content-Range': f'bytes */{n}'})
        self.send_response(206 if r else 200); self.send_header('Content-Type', kind); self.send_header('Accept-Ranges', 'bytes'); self.send_header('Content-Length', str(b - a + 1))
        if r: self.send_header('Content-Range', f'bytes {a}-{b}/{n}')
        self.end_headers()
        if self.command == 'HEAD': return
        with open(f, 'rb') as h:
            h.seek(a); left = b - a + 1; stop = int(n * only)
            while left > 0 and h.tell() < stop:
                c = h.read(min(1 << (14 if drip else 18), left))
                if not c: break
                self.wfile.write(c); left -= len(c)
                if drip: time.sleep(len(c) / drip)
                if cap and b - a + 1 - left >= cap: self.close_connection = True; self.wfile.flush(); self.connection.close(); return
_L = {}
def logo(i):
    if i not in _L:
        from PIL import Image, ImageDraw, ImageFont; import io
        n = byid.get(f'tt{9000000 + i}', {'name': 'Lab'})['name'][:18].upper(); im = Image.new('RGBA', (800, 260)); d = ImageDraw.Draw(im); d.text((10, 60), n, fill='white', font_size=90); b = io.BytesIO(); im.save(b, 'PNG'); _L[i] = b.getvalue()
    return _L[i]
# Stremio's own service, as far as the app asks it: one account with six profiles.
PEOPLE = {k: dict(name=n, pin=p, avatar=a, canManageAddons=m) for k, n, p, a, m in (('a1', 'Alex', '1234', 0, True), ('b2', 'Robin', '', 1, True), ('c3', 'Sam', '2222', 4, True), ('d4', 'Kim', '3333', 6, False), ('e5', 'Charlie', '4444', 8, True), ('f6', 'Noor', '5555', 9, True))}
ADDONS, LIBS, CALLS = {}, {}, []
def user(uid):
    main = uid == 'a1'
    return dict(_id=uid, email='alex@example.com', avatar=None, lastModified=iso(now), dateRegistered='2020-01-01T00:00:00Z', trakt=None, premium_expire='2999-01-01T00:00:00Z' if main else None, parent_id=None if main else 'a1', gdpr_consent={'tos': True, 'privacy': True, 'marketing': False, 'from': 'lab'},
        features=dict(profiles=6, catalogWeights=True, streamPresets=True, downloads=True), premiumPrefs=dict(catalogWeights=PEOPLE[uid].get('weights'), streamPresets=PEOPLE[uid].get('presets'), userProfiles={k: dict(name=v['name'], hasPin=bool(v['pin']), avatar=v['avatar'], canManageAddons=v['canManageAddons'], locked=False) for k, v in PEOPLE.items()}))
def addons(uid):
    if uid not in ADDONS:
        kinds = {'a1': ('films', 'subs', 'tv', 'plaintv', 'iptv'), 'b2': ('many',)}.get(uid, ('films',))
        ADDONS[uid] = [dict(manifest=manifest(k), transportUrl=f'{BASE}/{k}/manifest.json', flags=dict(official=k == 'subs', protected=False)) for k in kinds]
    return ADDONS[uid]
def library(uid):
    if uid not in LIBS:
        n = list(PEOPLE).index(uid); pool = (films + shows)[n * 9: n * 9 + 9]
        LIBS[uid] = {m['id']: dict(_id=m['id'], name=m['name'], type=m['type'], poster=m.get('poster'), posterShape='poster', removed=False, temp=False, _ctime=iso(now), _mtime=iso(now - datetime.timedelta(hours=i)), state=dict(lastWatched=iso(now - datetime.timedelta(hours=i)), timeWatched=1, timeOffset=600000, overallTimeWatched=1, timesWatched=0, flaggedWatched=0, duration=5400000, video_id=m['id'], watched=None, noNotif=False), behaviorHints=dict(defaultVideoId=m['id'], featuredVideoId=None, hasScheduledVideos=False)) for i, m in enumerate(pool)}
    return LIBS[uid]
def api(what, b):
    uid = (b.get('authKey') or '').split('-')[-1]; no = lambda m, c=1: {'error': {'message': m, 'code': c}}
    CALLS.append(what); open(HERE + '/api.log', 'a').write(json.dumps({'ask': what, **b})[:400] + '\n')
    if what in ('login', 'loginWithToken'):
        uid = b['token'].split('-')[-1] if 'token' in b else 'a1'; return {'result': dict(authKey=f'key-{uid}', user=user(uid))}
    if what == 'supporterToken': return {'result': dict(token='pass-' + b['audience'], expiresIn=3600)} if uid == 'a1' else no('Not a supporter')
    if what in ('getModal', 'getNotification'): return {'result': None}
    if what in ('events', 'seekLog', 'logout'): return {'result': {'success': True}}
    if uid not in PEOPLE: return no('Session does not exist')
    if what == 'getUser': return {'result': user(uid)}
    if what == 'saveUser': return {'result': {'success': True}}
    if what == 'addonCollectionGet': return {'result': dict(addons=addons(uid), lastModified=iso(now))}
    if what == 'addonCollectionSet': ADDONS[uid] = b['addons']; return {'result': {'success': True}}
    if what == 'datastoreMeta': return {'result': [[k, int(datetime.datetime.fromisoformat(v['_mtime'].replace('Z', '+00:00')).timestamp() * 1000)] for k, v in library(uid).items()]}
    if what == 'datastoreGet': ids = b.get('ids') or []; return {'result': [v for k, v in library(uid).items() if b.get('all') or k in ids]}
    if what == 'datastorePut':
        for c in b['changes']: library(uid)[c['_id']] = c
        return {'result': {'success': True}}
    if not what.startswith('premiumPrefs/'): return no('Unknown ' + what)
    if uid != 'a1' and not what.endswith(('saveCatalogWeights', 'saveStreamPresets')): return no('Only the master account')
    what = what.split('/')[1]; pid = b.get('profileId')
    if what == 'authenticateProfile':
        if pid not in PEOPLE: return no('Profile not found')
        if PEOPLE[pid]['pin'] and PEOPLE[pid]['pin'] != b['pin']: return no('Incorrect PIN.', 54)
        return {'result': dict(authKey=f'key-{pid}', user=user(pid))}
    if what == 'createProfile':
        pid = 'n%d' % len(PEOPLE); PEOPLE[pid] = dict(name=b['name'], pin=b['pin'] or '', avatar=b['avatar'], canManageAddons=b['canManageAddons']); return {'result': {'success': True}}
    if what == 'updateProfile':
        for k in ('name', 'pin', 'avatar', 'canManageAddons'):
            if b.get(k) is not None: PEOPLE[pid][k] = b[k]
        return {'result': {'success': True}}
    if what == 'deleteProfile': PEOPLE.pop(pid); return {'result': {'success': True}}
    if what == 'saveCatalogWeights': PEOPLE[uid]['weights'] = b['catalogWeights']; return {'result': {'success': True}}
    if what == 'saveStreamPresets': PEOPLE[uid]['presets'] = b['streamPresets']; return {'result': {'success': True}}
    return no('Unknown ' + what)
def do_POST(self):
    b = json.loads(self.rfile.read(int(self.headers.get('Content-Length', 0))) or b'{}'); time.sleep(.1)
    if self.path.endswith('/subsync'):
        open(HERE + '/api.log', 'a').write('SUBSYNC ' + json.dumps(b) + '\n'); time.sleep(1.5); return self.send({'subtitles': [dict(id='0', lang='eng', url=f'{BASE}/media/eng.srt', subGroup=1, subGroupOffset=2500), dict(id='1', lang='dan', url=f'{BASE}/media/dan.srt', subGroup=0)]})
    self.send(api(urlsplit(self.path).path.split('/api/', 1)[-1], b))
H.do_POST = do_POST
class S(ThreadingHTTPServer): daemon_threads = True; request_queue_size = 128
if __name__ == '__main__':
    import ssl, threading; pem = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'cert.pem')
    if os.path.exists(pem):
        t = S(('0.0.0.0', 7443), H); c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(pem); t.socket = c.wrap_socket(t.socket, server_side=True, do_handshake_on_connect=False); threading.Thread(target=t.serve_forever, daemon=True).start()
    S(('0.0.0.0', 7001), H).serve_forever()
