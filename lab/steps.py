
h = find('stremio-native.exe - System Error')
if h: u.PostMessageW(h, 0x10, 0, 0)
import shutil; shutil.rmtree(DATA, ignore_errors=True); say('data gone', not os.path.exists(DATA))
start(); time.sleep(1); shot('s1', None, 1000); time.sleep(4); shot('s2', None, 1000); time.sleep(8); shot('s3', None, 1000); windows()
key(0x0D); time.sleep(2); shot('s4', None, 1000)
key(0x1B); time.sleep(3); shot('s5', None, 1000)
log(40)
