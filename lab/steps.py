STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 7
ok
wait 14
up
wait 2
up
wait 2
down
wait 1
down
wait 1
down
wait 1
down
wait 2
shot a1
ok
wait 14
shot a2
down
wait 3
shot a3
right
wait 2
ok
wait 14
shot a4
up
wait 5
shot a5
down
wait 14
down
wait 3
right
wait 2
ok
wait 5
shot a6
back
wait 2
back
wait 2
back
wait 5
shot a7
up
wait 2
up
wait 2
ok
wait 5
shot a8
back
wait 3
back
wait 3
up
wait 2
up
wait 2
up
wait 2
ok
wait 4
shot b1
down
wait 3
down
wait 3
shot b2
ok
wait 9
shot b3
back
wait 5
back
wait 3
back
wait 3
up
wait 2
down
wait 1
down
wait 1
down
wait 1
down
wait 1
down
wait 1
ok
wait 5
shot b4
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
