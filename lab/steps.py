GONE = "sh svc wifi disable; svc data disable; sleep 1; ip link set eth0 down; ip link set wlan0 down; sleep 2; ping -c 1 -W 2 10.0.2.2 | tail -2"
BACK = "sh ip link set eth0 up; ip link set wlan0 up; svc wifi enable; svc data enable; sleep 6; ping -c 1 -W 2 10.0.2.2 | tail -2"
STEPS = f"""
sh setprop debug.stremiotv.log 1
start
wait 22
shot e0
sh am force-stop io.github.skolebot.stremiotv
{GONE}
start
wait 4
shot e1
wait 8
shot e2
down
wait 1.5
down
wait 2
shot e3
right
wait 1
ok
wait 4
shot e4
{BACK}
wait 12
shot e5
ok
wait 18
shot e6
{GONE}
wait 95
shot e7
{BACK}
wait 15
shot e8
back
wait 2
back
wait 3
shot e9
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
