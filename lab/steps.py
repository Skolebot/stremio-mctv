STEPS = """
start
wait 10
back
wait 3
down right ok
wait 8
shot playing
up
wait 2
shot buttons
down ok
wait 2
shot words
down down ok
wait 5
shot danish
sh dumpsys media.audio_flinger | grep -ci "standby: no"
back
wait 1
left
wait 1
shot seek
back back
wait 3
shot film
down down
wait 2
shot parts
up up right ok
wait 3
shot sources
down down down ok
wait 9
shot lower
back back back
wait 2
right right right right down
text wint
wait 3
shot search
home
wait 3
sh dumpsys activity activities | grep -i "mResumedActivity"
start
wait 3
shot again
"""
