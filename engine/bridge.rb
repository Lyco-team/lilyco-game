# Runs in the actual mkxp-z RGSS3 process before rgss_main.
LilycoJson = HTTPLite::JSON

module LilycoGame
  ROOT = ENV['LILYCO_GAME_SESSION'] || __dir__
  DIRECTIONS = { 'down' => 2, 'left' => 4, 'right' => 6, 'up' => 8 }.freeze
  BUTTONS = {
    'down' => :DOWN, 'left' => :LEFT, 'right' => :RIGHT, 'up' => :UP,
    'confirm' => :C, 'cancel' => :B
  }.freeze

  def self.tick
    frame = Graphics.frame_count
    return if @last_frame == frame
    @last_frame = frame

    # Some native handlers run their own modal loop. Keep serving its frames.
    answer_modal_action if @pending_action
    advance
    take_request unless @active
    publish('state.json', snapshot) if frame % 12 == 1
    Live.update if defined?(Live)
  rescue StandardError => error
    warn("[lilyco] #{error.class}: #{error.message}")
  rescue Exception => error # rubocop:disable Lint/RescueException
    # MKXPError inherits straight from Exception, so a bare rescue misses it and
    # the engine turns it into a blocking "MKXPError occured" dialog.
    raise if error.is_a?(SystemExit) || error.is_a?(Interrupt)
    warn("[lilyco] #{error.class}: #{error.message}")
  end

  def self.answer_modal_action
    pending = @pending_action
    @pending_action = nil
    reply(pending[:id], Semantic.result(nil, settling: true))
    pending[:answered] = true
  end

  def self.advance
    return unless @active

    @remaining -= 1
    return if @remaining > 0

    state = snapshot
    publish('state.json', state)
    publish('reply.json', { 'id' => @active.fetch('id'), 'state' => state })
    @active = nil
  end

  def self.take_request
    path = File.join(ROOT, 'request.json')
    return unless File.file?(path)

    # A half-written or malformed request must never escape into the game loop:
    # dropping it costs one command, letting it raise kills the whole frame.
    begin
      request = LilycoJson.parse(File.read(path))
    rescue Exception => error # rubocop:disable Lint/RescueException
      # MKXPError inherits straight from Exception.
      warn("[lilyco] ignored an unreadable request: #{error.class}: #{error.message}")
      request = nil
    ensure
      File.delete(path) if File.file?(path)
    end
    return unless request.is_a?(Hash) && request['id'].is_a?(String)

    if %w[observe act catalog flags route event scenes window trainer trainer-report gallery].include?(request['key'])
      handle_semantic(request)
      return
    end
    if request['key'] == 'quit'
      publish('reply.json', { 'id' => request.fetch('id'), 'state' => snapshot })
      LilycoCompat.exit
      return
    end
    if request['key'] == 'capture'
      save_frame
      publish('reply.json', { 'id' => request.fetch('id'), 'state' => snapshot })
      return
    end
    if request['key'] == 'name'
      error = submit_name(request['text'])
      state = snapshot
      publish('state.json', state)
      publish('reply.json', { 'id' => request.fetch('id'), 'state' => state, 'error' => error })
      return
    end
    return unless BUTTONS.key?(request['key']) && (1..120).include?(request['frames'])

    @active = request
    @remaining = request.fetch('frames')
  end

  def self.handle_semantic(request)
    value = case request['key']
    when 'observe' then Semantic.observation
    when 'act'
      pending = { id: request.fetch('id'), answered: false }
      @pending_action = pending
      result = Semantic.act(request.fetch('payload'))
      return if pending[:answered]
      result
    when 'catalog' then Semantic.catalog(request.fetch('payload'))
    when 'flags' then Semantic.flags(request.fetch('payload'))
    when 'route' then Semantic.route(request.fetch('payload'))
    when 'event' then { 'event' => Semantic.event_commands(request.fetch('payload')) }
    when 'scenes' then Semantic.scene_inventory
    when 'trainer' then { 'error' => Trainer.apply(request.fetch('payload')), 'report' => Trainer.report({}), 'observation' => Semantic.observation }
    when 'trainer-report' then Trainer.report(request['payload'] || {})
    when 'gallery' then Trainer.gallery(request['payload'] || {})
    when 'window' then { 'window' => Semantic.window_page(request.fetch('payload')) }
    end
    reply(request.fetch('id'), value)
  rescue StandardError => error
    warn("[lilyco] semantic bridge: #{error.class}: #{error.message} at #{error.backtrace&.first}")
    unless pending && pending[:answered]
      publish('reply.json', { 'id' => request.fetch('id'), 'state' => snapshot, 'error' => 'The semantic bridge could not read or act on this scene' })
    end
  ensure
    @pending_action = nil if pending && @pending_action.equal?(pending)
  end

  def self.reply(id, value)
    state = snapshot
    publish('state.json', state)
    publish('reply.json', { 'id' => id, 'state' => state, 'value' => value })
  end

  def self.with_pulse(button)
    previous = @scoped_button
    @scoped_button = button
    yield
  ensure
    @scoped_button = previous
  end

  def self.submit_name(text)
    scene = LilycoCompat.scene
    return 'The game is not accepting a name' unless LilycoCompat.kind?(scene, :Scene_Name)

    edit = scene.instance_variable_get(:@edit_window)
    return 'The name editor is still opening' unless edit && !edit.disposed?
    max = scene.instance_variable_get(:@max_char)
    unless text.is_a?(String) && text.length.between?(1, max)
      return 'The name is too long for this game'
    end
    while edit.back
      # Use the original name editor to clear the current entry.
    end
    text.each_char { |char| edit.add(char) }
    scene.send(:on_input_ok)
    nil
  end

  def self.save_frame
    frame = Graphics.snap_to_bitmap
    scratch = File.join(ROOT, 'frame.tmp.png')
    frame.to_file(scratch)
    File.rename(scratch, File.join(ROOT, 'frame.png'))
  ensure
    frame.dispose if frame
  end

  def self.direction
    return DIRECTIONS[@active.fetch('key')] if @active
    return unless @held_move
    scene, direction, expires = @held_move
    if !scene.equal?(LilycoCompat.scene) || !Semantic.map_input_ready?(scene) ||
        Process.clock_gettime(Process::CLOCK_MONOTONIC) >= expires
      @held_move = nil
      return
    end
    direction
  end

  def self.hold_move(scene, key)
    if key.nil?
      @held_move = nil
      return nil
    end
    direction = DIRECTIONS[key]
    return 'The player cannot move right now' unless direction && Semantic.map_input_ready?(scene)
    @held_move = [scene, direction, Process.clock_gettime(Process::CLOCK_MONOTONIC) + 0.8]
    nil
  end

  def self.pressed?(button, mode)
    return false unless @active

    expected = BUTTONS[@active.fetch('key')]
    constant = Input.const_get(expected) if Input.const_defined?(expected)
    return false unless button == expected || button == constant

    elapsed = @active.fetch('frames') - @remaining
    case mode
    when :press then true
    when :trigger then elapsed.zero?
    when :repeat then elapsed.zero? || (elapsed >= 20 && elapsed % 6 == 0)
    end
  end

  def self.input?(button, mode)
    return pressed?(button, mode) || yield unless @scoped_button
    button == @scoped_button || (Input.const_defined?(@scoped_button) && button == Input.const_get(@scoped_button))
  end

  def self.snapshot
    scene = LilycoCompat.scene
    name = scene ? scene.class.name : 'starting'
    limit = scene.instance_variable_get(:@max_char) if name == 'Scene_Name'
    {
      'pid' => Process.pid, 'semantic_version' => 4, 'scene' => name, 'player' => (position if LilycoCompat.kind?(scene, :Scene_Map)),
      'ui' => { 'busy' => LilycoCompat.message_busy?,
                'choice' => LilycoCompat.message_choice?,
                'name_limit' => limit,
                'time_ms' => (Time.now.to_f * 1_000).to_i }
    }
  end

  def self.position
    return unless $game_player && $game_map

    x = $game_player.x
    y = $game_player.y
    allowed = DIRECTIONS.filter_map do |key, direction|
      key if $game_player.passable?(x, y, direction)
    end
    { 'map_id' => $game_map.map_id, 'x' => x, 'y' => y, 'allowed' => allowed }
  end

  def self.encode(value)
    case value
    when String
      '"' + value.encode(Encoding::UTF_8, invalid: :replace, undef: :replace).each_codepoint.map { |code|
        case code
        when 34, 92 then 92.chr + code.chr
        when 0..31 then 92.chr + 'u%04x' % code
        else code.chr(Encoding::UTF_8)
        end
      }.join + '"'
    when Integer, TrueClass, FalseClass then value.to_s
    when Float then value.finite? ? value.to_s : 'null'
    when NilClass then 'null'
    when Array then '[' + value.map { |item| encode(item) }.join(',') + ']'
    when Hash then '{' + value.map { |key, item| encode(key) + ':' + encode(item) }.join(',') + '}'
    end
  end

  def self.publish(name, data)
    path = File.join(ROOT, name)
    scratch = "#{path}.#{Process.pid}.tmp"
    File.write(scratch, encode(data))
    File.rename(scratch, path)
  end
end

# Routes the game's input queries through the queued step, if any.
# `update` itself is wrapped by bootstrap.rb, which also drives LilycoGame.tick.
module Input
  class << self
    alias_method :lilyco_original_press?, :press? unless method_defined?(:lilyco_original_press?)
    alias_method :lilyco_original_trigger?, :trigger? unless method_defined?(:lilyco_original_trigger?)
    alias_method :lilyco_original_repeat?, :repeat? unless method_defined?(:lilyco_original_repeat?)
    alias_method :lilyco_original_dir4, :dir4 unless method_defined?(:lilyco_original_dir4)
    alias_method :lilyco_original_dir8, :dir8 unless method_defined?(:lilyco_original_dir8)

    def press?(key)
      LilycoGame.input?(key, :press) { lilyco_original_press?(key) }
    end

    def trigger?(key)
      LilycoGame.input?(key, :trigger) { lilyco_original_trigger?(key) }
    end

    def repeat?(key)
      LilycoGame.input?(key, :repeat) { lilyco_original_repeat?(key) }
    end

    def dir4
      LilycoGame.direction || lilyco_original_dir4
    end

    def dir8
      LilycoGame.direction || lilyco_original_dir8
    end
  end
end
