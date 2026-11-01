class Simulation:
    measurement = "scheduler_dispatch"

    def prepare(self, config):
        pass

    def deliver(self, absolute):
        pass

    def prepare_ahead(self, absolute):
        pass

    def close(self):
        pass


class GstDecode:
    """Bounded decoder queue. Measures decoded-frame delivery, never display time.

    The final two frames are retained while the next loop is seeked/prerolled.
    This bounds memory and avoids starting a seek at frame zero's deadline.
    It is not a claim of seamless hardware presentation.
    """
    measurement = "decoded_frame_delivery"

    def __init__(self, path, decoder):
        import gi
        gi.require_version("Gst", "1.0")
        from gi.repository import Gst
        from .media import inspect
        self.Gst = Gst
        Gst.init(None)
        self.metadata = inspect(path)
        if decoder not in ("avdec_h264", "v4l2h264dec"):
            raise ValueError("unsupported decoder")
        self.pipeline = Gst.parse_launch(
            'filesrc name=input ! qtdemux ! h264parse ! ' + decoder +
            ' ! appsink name=frames sync=false max-buffers=4 drop=false')
        self.pipeline.get_by_name("input").set_property("location", str(path))
        self.sink = self.pipeline.get_by_name("frames")
        self.loop = 0
        self.next_index = 0
        self.first = None
        self.tail = {}

    def prepare(self, config):
        if any(self.metadata[key] != config[key] for key in ("fps", "frames")):
            raise ValueError("video does not match session frame rate/count")
        self.frame_count = config["frames"]
        self.pipeline.set_state(self.Gst.State.PLAYING)
        self.first = self.pull()

    def pull(self):
        sample = self.sink.emit("try-pull-sample", 2 * self.Gst.SECOND)
        if sample is None:
            message = self.pipeline.get_bus().pop_filtered(self.Gst.MessageType.ERROR)
            detail = str(message.parse_error()) if message else "EOS or decoder timeout"
            raise RuntimeError(detail)
        return sample

    def seek_loop(self, loop):
        if not self.pipeline.seek_simple(self.Gst.Format.TIME,
                self.Gst.SeekFlags.FLUSH | self.Gst.SeekFlags.KEY_UNIT, 0):
            raise RuntimeError("loop seek failed")
        self.loop, self.next_index = loop, 0
        self.first = self.pull()

    def take_next(self):
        sample = self.first if self.first is not None else self.pull()
        self.first = None
        buffer = sample.get_buffer()
        expected = self.next_index / self.metadata["fps"]
        if buffer.pts == self.Gst.CLOCK_TIME_NONE or abs(buffer.pts / self.Gst.SECOND - expected) > 0.001:
            raise RuntimeError("decoded PTS does not match frame index")
        self.next_index += 1
        return sample

    def deliver(self, absolute):
        self.tail = {key: sample for key, sample in self.tail.items() if key >= absolute}
        if absolute in self.tail:
            self.tail.pop(absolute)
            return
        loop, index = divmod(absolute, self.frame_count)
        if loop != self.loop:
            self.seek_loop(loop)
        while self.next_index <= index:
            self.take_next()

    def prepare_ahead(self, absolute):
        loop, index = divmod(absolute, self.frame_count)
        if self.frame_count >= 3 and index >= self.frame_count - 3 and self.loop == loop:
            # Snapshot at most two remaining samples before flushing the decoder.
            # The next loop's first sample stays ready while these are delivered.
            while self.next_index < self.frame_count:
                key = loop * self.frame_count + self.next_index
                self.tail[key] = self.take_next()
            self.seek_loop(loop + 1)

    def close(self):
        self.pipeline.set_state(self.Gst.State.NULL)
        self.tail.clear()
        self.first = None
