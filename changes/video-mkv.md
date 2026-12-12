### Added

- **Video: save a video as MKV** ([#2667](https://github.com/anefzaoui/misterdownloadmanager/issues/2667)): in **Download video from a page**, the box after **File name** (a playlist's **Quality**) chooses MP4 or **MKV**. An MKV takes every stream as it comes, whatever its codec, with the sound and the subtitles put into the video as tracks of their own, copied and never encoded again. It needs ffmpeg; the choice is kept for the next video, a playlist's videos and the browser's video button. On the command line: `video-get --container mkv` and `playlist-get --container mkv`.
