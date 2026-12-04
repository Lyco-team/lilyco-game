module LilycoGame
  module Live
    extend self

    OBSERVATION = 'live-state.json'
    FRAME = 'live-frame.rgba'
    STATE_STEP = 0.10
    FRAME_STEP = 0.05

    def update
      now = Process.clock_gettime(Process::CLOCK_MONOTONIC)
      if now >= (@next_state || 0)
        @next_state = now + STATE_STEP
        update_observation
      end

      return if now < (@next_frame || 0)
      @next_frame = now + FRAME_STEP
      update_frame
    rescue StandardError => error
      warn("[lilyco] live update paused: #{error.class}: #{error.message}") unless @failed
      @failed = true
      @next_frame = now + 1
    end

    # A reader signals interest either by holding an exclusive flock on the
    # lock file (the desktop server does that) or by leaving a plain marker
    # file behind (Android has no shared lock family with the game process, so
    # its in-app server drops a marker instead).
    def requested?(name)
      marker = File.join(ROOT, name.sub(/\.lock\z/, '.on'))
      return true if File.exist?(marker)
      path = File.join(ROOT, name)
      return false unless File.exist?(path)
      File.open(path, File::RDWR) { |file| !file.flock(File::LOCK_EX | File::LOCK_NB) }
    end

    def update_observation
      unless requested?('live-state.lock') && LilycoCompat.scene
        @observation = nil
        remove_file(OBSERVATION)
        return
      end

      next_state = Semantic.observation
      state = next_state['state']
      ui = state['ui'].reject { |key, _value| key == 'time_ms' }
      comparable = next_state.merge('state' => state.merge('ui' => ui))
      return if comparable == @observation

      @observation = comparable
      LilycoGame.publish(OBSERVATION, next_state)
    end

    def update_frame
      unless requested?('live-frame.lock') && LilycoCompat.scene
        @last_pixels = nil
        remove_file(FRAME)
        return
      end

      bitmap = Graphics.snap_to_bitmap
      pixels = bitmap.raw_data
      return if pixels == @last_pixels
      @last_pixels = pixels
      path = File.join(ROOT, FRAME)
      scratch = "#{path}.#{Process.pid}.tmp"
      File.open(scratch, 'wb') { |file| file.write([bitmap.width, bitmap.height].pack('n2'), pixels) }
      File.rename(scratch, path)
    ensure
      bitmap.dispose if bitmap
    end

    def remove_file(name)
      path = File.join(ROOT, name)
      File.delete(path) if File.exist?(path)
    end

    at_exit do
      remove_file(OBSERVATION)
      remove_file(FRAME)
    end
  end
end
