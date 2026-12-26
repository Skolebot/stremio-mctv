STEPS = """
start
wait 10
back
wait 3
ok
wait 14
shot playing
hold ok
wait 1
up
wait 2
shot buttons
playpause
wait 6
shot paused
playpause
wait 6
down ok
wait 1
down down down ok
wait 3
shot words
ok
wait 2
shot stopped
back
wait 6
back
wait 3
shot film
right ok
wait 3
shot sources
back back
wait 2
down down down down down down
wait 3
shot deep
sh dumpsys SurfaceFlinger --latency-clear; logcat -d -s ActivityManager:E | grep -i anr | head
back back
wait 2
sh dumpsys activity activities | grep -i "mResumedActivity"
"""
