# Runs in the actual mkxp-z RGSS3 process before rgss_main.
LilycoJson = HTTPLite::JSON

module LilycoBlackSouls
  ROOT = ENV.fetch('LILYCO_BLACKSOULS_SESSION')
  DIRECTIONS = { 'down' => 2, 'left' => 4, 'right' => 6, 'up' => 8 }.freeze
  BUTTONS = {
    'down' => :DOWN, 'left' => :LEFT, 'right' => :RIGHT, 'up' => :UP,
    'confirm' => :C, 'cancel' => :B
  }.freeze

  def self.tick
    return if @inside_tick

    begin
      @inside_tick = true
      @frame = (@frame || 0) + 1
      advance
      take_request unless @active
      publish('state.json', snapshot) if @frame % 12 == 1
    rescue SystemCallError, RuntimeError => error
      warn("[lilyco] #{error.message}")
    ensure
      @inside_tick = false
    end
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

    request = LilycoJson.parse(File.read(path))
    File.delete(path)
    return unless request['id'].is_a?(String)

    if %w[observe act catalog flags route event].include?(request['key'])
      handle_semantic(request)
      return
    end
    if request['key'] == 'quit'
      publish('reply.json', { 'id' => request.fetch('id'), 'state' => snapshot })
      SceneManager.exit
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
    when 'act' then Semantic.act(request.fetch('payload'))
    when 'catalog' then Semantic.catalog(request.fetch('payload'))
    when 'flags' then Semantic.flags(request.fetch('payload'))
    when 'route' then Semantic.route(request.fetch('payload'))
    when 'event' then { 'event' => Semantic.event_commands(request.fetch('payload')) }
    end
    state = snapshot
    publish('state.json', state)
    publish('reply.json', { 'id' => request.fetch('id'), 'state' => state, 'value' => value })
  rescue StandardError => error
    warn("[lilyco] semantic bridge: #{error.class}: #{error.message} at #{error.backtrace&.first}")
    publish('reply.json', { 'id' => request.fetch('id'), 'state' => snapshot, 'error' => 'The semantic bridge could not read or act on this scene' })
  end

  def self.submit_name(text)
    scene = SceneManager.scene
    return 'The game is not accepting a name' unless scene.is_a?(Scene_Name)

    edit = scene.instance_variable_get(:@edit_window)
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
    @active && DIRECTIONS[@active.fetch('key')]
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

  def self.snapshot
    scene = SceneManager.scene
    name = scene ? scene.class.name : 'starting'
    limit = scene.instance_variable_get(:@max_char) if name == 'Scene_Name'
    {
      'pid' => Process.pid, 'semantic_version' => 2, 'scene' => name, 'player' => (position if name == 'Scene_Map'),
      'ui' => { 'busy' => !!($game_message && $game_message.busy?),
                'choice' => !!($game_message && $game_message.choice?),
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

module Input
  class << self
    alias_method :lilyco_original_update, :update
    alias_method :lilyco_original_press?, :press?
    alias_method :lilyco_original_trigger?, :trigger?
    alias_method :lilyco_original_repeat?, :repeat?
    alias_method :lilyco_original_dir4, :dir4
    alias_method :lilyco_original_dir8, :dir8

    def update
      lilyco_original_update
      LilycoBlackSouls.tick
    end

    def press?(key)
      LilycoBlackSouls.pressed?(key, :press) || lilyco_original_press?(key)
    end

    def trigger?(key)
      LilycoBlackSouls.pressed?(key, :trigger) || lilyco_original_trigger?(key)
    end

    def repeat?(key)
      LilycoBlackSouls.pressed?(key, :repeat) || lilyco_original_repeat?(key)
    end

    def dir4
      LilycoBlackSouls.direction || lilyco_original_dir4
    end

    def dir8
      LilycoBlackSouls.direction || lilyco_original_dir8
    end
  end
end
