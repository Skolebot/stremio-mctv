STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 7
ok
wait 14
shot a1
wait 5
shot a2
down
wait 2
shot a3
right
wait 1
ok
wait 15
shot b1
right
wait 1
shot b2
wait 3
held right 2.5
shot b3
wait 4
shot b4
up ok
wait 2
shot b5
back
down down right ok
wait 6
shot b6
back back
wait 2
ok
wait 11
shot b7
ok
wait 3
home
wait 5
start
wait 5
shot b8
back
wait 1
back
wait 4
shot b9
down down
wait 2
shot c0
back back
wait 3
up up
wait 1
shot c1
down down down ok
wait 9
shot c2
ok
wait 14
shot c3
up
wait 12
shot c4
back
wait 4
shot c5
up ok
wait 4
shot c6
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL|Graphics|Native Heap|Java Heap|Code"
sh top -b -n 1 | head -14
"""
