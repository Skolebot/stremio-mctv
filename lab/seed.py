#!/usr/bin/env python3
"""Fills the app's database with a made-up account: add-ons of the lab, a library, things half watched."""
import json, sqlite3, sys, urllib.request, datetime, random, os
db = sys.argv[1]; kinds = (sys.argv[2] if len(sys.argv) > 2 else 'films,subs').split(','); items = int(os.environ.get('ITEMS', '120')); half = int(os.environ.get('HALF', '40'))
now = datetime.datetime.now(datetime.timezone.utc); iso = lambda d: d.strftime('%Y-%m-%dT%H:%M:%S.%f')[:-3] + 'Z'
get = lambda p: json.load(urllib.request.urlopen('http://films.lab:7001/' + p, timeout=20))
addons = [dict(manifest=get(k + '/manifest.json') if k != 'dead' else dict(id='dead', version='1.0.0', name='Dead', types=['movie'], resources=['catalog', 'stream'], idPrefixes=['tt'], catalogs=[dict(type='movie', id='x', name='Dead row')]), transportUrl=f'http://films.lab:{7001 if k != "dead" else 7999}/{k}/manifest.json', flags=dict(official=False, protected=False)) for k in kinds if k]
user = dict(_id='lab', email='alex@example.com', avatar=None, lastModified=iso(now), dateRegistered='2020-01-01T00:00:00Z', trakt=None, premium_expire=None, gdpr_consent=dict(tos=True, privacy=True, marketing=False))
user['gdpr_consent']['from'] = 'lab'
SET = dict(interfaceLanguage='eng', interfaceScale=100, hideSpoilers=False, gamepadSupport=False, streamingServerUrl='http://127.0.0.1:11470/', playerType=None, bingeWatching=True, playInBackground=True, hardwareDecoding=True, gpuVideoProcessing=False, videoMode=None, frameRateMatchingStrategy='Disabled', nextVideoNotificationDuration=35000, audioPassthrough=False, audioLanguage='eng', secondaryAudioLanguage=None, subtitlesLanguage='eng', secondarySubtitlesLanguage=None, subtitlesAutoSelect=True, subtitlesSize=100, subtitlesFont='Roboto', subtitlesBold=False, subtitlesOffset=5, subtitlesTextColor='#FFFFFFFF', subtitlesBackgroundColor='#00000000', subtitlesOutlineColor='#000000', subtitlesOpacity=100, assSubtitlesStyling=False, escExitFullscreen=True, seekTimeDuration=10000, seekShortTimeDuration=3000, pauseOnMinimize=False, quitOnClose=True, surroundSound=False, streamingServerWarningDismissed=None, serverInForeground=False, sendCrashReports=True, discordRpcEnabled=False)
import urllib.request as _r
addons.append(dict(manifest=json.load(_r.urlopen(_r.Request('https://v3-cinemeta.strem.io/manifest.json', headers={'User-Agent': 'x'}), timeout=30)), transportUrl='https://v3-cinemeta.strem.io/manifest.json', flags=dict(official=True, protected=False)))
profile = dict(auth=dict(key='lab-key', user=user), addons=addons, addonsLocked=False, settings={**SET, **json.loads(os.environ.get('SETTINGS', '{}'))})
R = random.Random(3); lib = {}
if 'films' in kinds:
    movies, shows = [], []
    for t, out in (('movie', movies), ('series', shows)):
        for s in (0, 50, 100): out += get(f'films/catalog/{t}/top/skip={s}.json')['metas']
    pool = [m for p in zip(movies, shows * 3) for m in p]; seen = set(); pool = [m for m in pool if not (m['id'] in seen or seen.add(m['id']))]
    for i, m in enumerate(pool[:items]):
        t = now - datetime.timedelta(hours=3 * i); part = i < half; dur = int(os.environ['DUR']) * (1 if os.environ.get('OLD') else 1000) if os.environ.get('DUR') else R.randint(22, 150) * 60000
        lib[m['id']] = dict(_id=m['id'], name=m['name'], type=m['type'], poster=m.get('poster'), posterShape='poster', removed=False, temp=False, _ctime=iso(t), _mtime=iso(t), state=dict(lastWatched=iso(t), timeWatched=1, timeOffset=int(dur * R.uniform(.05, .95)) if part else 0, overallTimeWatched=1, timesWatched=0 if part else i % 3, flaggedWatched=0, duration=dur, video_id=(m['id'] + ':1:3' if m['type'] == 'series' else m['id']), watched=None, noNotif=False), behaviorHints=dict(defaultVideoId=m['id'] if m['type'] == 'movie' else None, featuredVideoId=None, hasScheduledVideos=m['type'] == 'series'))
c = sqlite3.connect(db); pid = c.execute('SELECT id FROM local_profiles LIMIT 1').fetchone()[0]
def put(k, v): c.execute('INSERT INTO profile_core_storage(profile_id,key,value) VALUES(?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET value=excluded.value', (pid, k, json.dumps(v)))
put('profile', profile); recent = sorted(lib.values(), key=lambda x: x['_mtime'], reverse=True)
put('library_recent', dict(uid='lab', items={x['_id']: x for x in recent[:200]})); put('library', dict(uid='lab', items={x['_id']: x for x in recent[200:]}))
if not os.environ.get('KEEP'): c.execute("DELETE FROM profile_core_storage WHERE key LIKE '%stream%' AND key NOT LIKE '%server%'")
c.commit(); print('seeded', pid, len(addons), 'add-ons', len(lib), 'titles')
