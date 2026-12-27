STEPS = """
start
shot s0
shot s1
shot s2
wait 7
shot s3
right right
wait 2
shot s4
ok
wait 3
shot s5
up ok
wait 1
shot s6
back
wait 2
left left
wait 1
ok
wait 5
shot s7
back
wait 1
up up
wait 1
shot s8
ok
wait 3
hold ok
wait 2
shot s9
wait 2
sh dumpsys gfxinfo io.github.skolebot.stremiotv | head -8
"""
