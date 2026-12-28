STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 7
ok
wait 16
down
wait 2
right
wait 1
sh input keyevent 85
wait 12
shot a1
left
wait 4
shot a2
wait 24
up
wait 2
shot a3
down
wait 1
right
wait 1
ok
wait 5
shot a4
back
wait 1
back
wait 12
shot a5
wait 14
shot a6
wait 12
shot a7
up
wait 2
shot a8
back
wait 2
back
wait 5
shot b1
back
wait 5
shot b2
sh am force-stop io.github.skolebot.stremiotv
wait 2
start
wait 9
shot b3
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
