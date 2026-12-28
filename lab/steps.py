STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 7
ok
wait 16
shot a1
down
wait 3
shot a2
down
wait 2
shot a3
up
right
wait 1
sh input keyevent 85
wait 14
shot b1
left
wait 3
shot b2
wait 2
sh input keyevent 104
wait 3
shot b3
down
wait 1
right right right
wait 2
shot b4
ok
wait 4
shot b5
back
wait 1
right ok
wait 4
shot b6
right ok
wait 14
shot b7
sh input keyevent 103
wait 3
shot b8
home
wait 6
start
wait 5
shot b9
back
wait 1
back
wait 4
back
wait 3
up up up
wait 1
shot c0
down down down ok
wait 9
shot c1
down
wait 1
right
wait 1
shot c2
ok
wait 12
shot c3
down
wait 1
right ok
wait 3
shot c4
back
wait 1
back
wait 5
shot c5
back back
wait 2
up up
wait 1
down down down down down ok
wait 3
shot c6
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL|Graphics|Native Heap|Java Heap|Code"
"""
