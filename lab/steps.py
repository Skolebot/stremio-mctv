STEPS = """
local adb uninstall io.github.skolebot.stremiotv; adb install rel.apk
sh mkdir -p /data/data/io.github.skolebot.stremiotv/files; echo 0.2.9 > /data/data/io.github.skolebot.stremiotv/files/pretend-version; chmod 777 /data/data/io.github.skolebot.stremiotv/files; chmod 666 /data/data/io.github.skolebot.stremiotv/files/pretend-version; chown -R $(stat -c %U:%G /data/data/io.github.skolebot.stremiotv) /data/data/io.github.skolebot.stremiotv/files; ls -la /data/data/io.github.skolebot.stremiotv/files
sh appops set io.github.skolebot.stremiotv REQUEST_INSTALL_PACKAGES allow
start
wait 8
ok
wait 50
back
wait 3
down down down down
wait 2
ok
wait 10
shot u1
sh dumpsys window | grep -i mCurrentFocus
right ok
wait 3
shot u2
wait 12
sh dumpsys package io.github.skolebot.stremiotv | grep -E "firstInstall|lastUpdate|versionName"
sh rm /data/data/io.github.skolebot.stremiotv/files/pretend-version
start
wait 10
shot u3
wait 25
sh ls /data/data/io.github.skolebot.stremiotv/files/updates
"""
