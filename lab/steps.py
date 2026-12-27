STEPS = """
local adb uninstall io.github.skolebot.stremiotv; adb install rel.apk
sh mkdir -p /data/data/io.github.skolebot.stremiotv/files; echo 0.2.9 > /data/data/io.github.skolebot.stremiotv/files/pretend-version; chmod 777 /data/data/io.github.skolebot.stremiotv/files; chmod 666 /data/data/io.github.skolebot.stremiotv/files/pretend-version; chown -R $(stat -c %U:%G /data/data/io.github.skolebot.stremiotv) /data/data/io.github.skolebot.stremiotv/files; ls -la /data/data/io.github.skolebot.stremiotv/files
start
wait 8
ok
wait 50
sh ls -la /data/data/io.github.skolebot.stremiotv/files/updates
back
wait 3
down down down down
wait 2
shot u1
ok
wait 8
shot u2
sh dumpsys window | grep -i mCurrentFocus
sh appops set io.github.skolebot.stremiotv REQUEST_INSTALL_PACKAGES allow
start
wait 4
ok
wait 8
shot u3
sh dumpsys window | grep -i mCurrentFocus
sh dumpsys package io.github.skolebot.stremiotv | grep -E "firstInstall|lastUpdate|versionName"
sh uiautomator dump /sdcard/u.xml >/dev/null; grep -o 'text="[^"]*"[^>]*bounds="[^"]*"' /sdcard/u.xml | sed 's/resource.*bounds/ bounds/' | head -12
right ok
wait 12
sh dumpsys package io.github.skolebot.stremiotv | grep -E "firstInstall|lastUpdate|versionName"
shot u4
start
wait 8
shot u5
"""
