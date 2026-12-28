STEPS = """
sh setprop debug.stremiotv.log 1
sh pm grant io.github.skolebot.tvhome android.permission.READ_TV_LISTINGS
start
wait 7
ok
wait 18
shot c1
sh content query --uri content://android.media.tv/watch_next_program --projection title:type:watch_next_type:season_display_number:episode_display_number:last_playback_position_millis:duration_millis:last_engagement_time_utc_millis
down
wait 2
right
wait 1.5
shot c2
down
wait 1.5
ok
wait 6
shot c3
back
wait 3
sh U=$(content query --uri content://android.media.tv/watch_next_program --projection intent_uri | head -1 | sed 's/.*intent_uri=//'); am force-stop io.github.skolebot.stremiotv; sleep 2; am start -W "$U"
wait 16
shot c4
down
wait 2
shot c5
back
wait 1
back
wait 4
shot c6
homestart
wait 8
shot c7
down
wait 2
shot c8
start
wait 5
shot c9
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
