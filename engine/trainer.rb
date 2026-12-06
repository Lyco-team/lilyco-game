# Trainer and debugging helpers for the live RGSS interpreter.
#
# Every entry point is deliberately defensive: a trainer call runs from the
# bridge tick inside the game loop, so a missing class or a game that keeps its
# data in an unexpected shape must produce a readable message instead of
# breaking the frame.
module LilycoGame
  module Trainer
    RECALL_NAME = /回想|回顧|ギャラリー|おもいで|思い出|gallery|recollect|memories/i
    CALL_COMMON_EVENT = 117
    MAP_EXTENSIONS = %w[rvdata2 rvdata rxdata].freeze
    OUTPUT_LIMIT = 8192

    module_function

    def apply(action)
      case action.fetch('action')
      when 'set_switch' then set_switch(action)
      when 'set_variable' then set_variable(action)
      when 'set_gold' then set_gold(action)
      when 'give_item' then give_item(action)
      when 'set_actor' then set_actor(action)
      when 'heal_party' then heal_party
      when 'teleport' then teleport(action)
      when 'common_event' then common_event(action)
      when 'unlock_recall' then unlock_recall(action)
      when 'eval' then evaluate(action)
      when 'open_debug' then open_debug
      when 'save' then save(action)
      else 'Unknown trainer action'
      end
    rescue StandardError => error
      warn("[lilyco] trainer failed: #{error.class}: #{error.message}")
      "The trainer could not change the game: #{error.class}: #{error.message}"
    end

    def report(query)
      maps = recall_maps
      map_id = query['map_id']&.to_i || maps.first&.fetch('id', nil)
      switches = map_id ? recall_switches(map_id) : []
      {
        'recall_maps' => maps,
        'map_id' => map_id,
        'recall_switches' => switches,
        'recall_unlocked' => switches.empty? ? false : switches.all? { |id| $game_switches[id] },
        'switch_total' => switch_total,
        'variable_total' => variable_total,
        'gold' => ($game_party.gold if $game_party),
        'party' => party_state,
        'debug_scene' => Object.const_defined?(:Scene_Debug),
        'last_result' => @last_result
      }
    end

    # ---- data modification -------------------------------------------------

    def set_switch(action)
      id = action.fetch('id').to_i
      raise ArgumentError, "switch #{id} is out of range" unless id.between?(1, switch_total)

      $game_switches[id] = truthy(action.fetch('value'))
      refresh_map
      nil
    end

    def set_variable(action)
      id = action.fetch('id').to_i
      raise ArgumentError, "variable #{id} is out of range" unless id.between?(1, variable_total)

      $game_variables[id] = action.fetch('value')
      refresh_map
      nil
    end

    def set_gold(action)
      raise ArgumentError, 'the game has no party' unless $game_party

      value = action.fetch('value').to_i
      raise ArgumentError, 'gold cannot be negative' if value.negative?

      $game_party.gain_gold(value - $game_party.gold)
      nil
    end

    def give_item(action)
      raise ArgumentError, 'the game has no party' unless $game_party

      kind = action.fetch('kind')
      id = action.fetch('id').to_i
      count = action.fetch('count', 1).to_i
      raise ArgumentError, 'count must be positive' unless count.positive?

      item = case kind
             when 'item' then $data_items[id]
             when 'weapon' then $data_weapons[id]
             when 'armor' then $data_armors[id]
             else raise ArgumentError, "unknown item kind #{kind}"
             end
      raise ArgumentError, "there is no #{kind} #{id}" unless item

      $game_party.gain_item(item, count)
      nil
    end

    def set_actor(action)
      id = action.fetch('id').to_i
      actor = $game_actors[id]
      raise ArgumentError, "there is no actor #{id}" unless actor

      level = action['level']
      actor.change_level(level.to_i, false) if level
      actor.hp = action['hp'].to_i if action['hp']
      actor.mp = action['mp'].to_i if action['mp']
      actor.recover_all if action['recover']
      nil
    end

    def heal_party
      raise ArgumentError, 'the game has no party' unless $game_party

      $game_party.members.each(&:recover_all)
      nil
    end

    def teleport(action)
      raise ArgumentError, 'the game has no player' unless $game_player

      map_id = action.fetch('map_id').to_i
      x = action.fetch('x').to_i
      y = action.fetch('y').to_i
      if LilycoCompat.kind?(LilycoCompat.scene, :Scene_Map)
        $game_player.reserve_transfer(map_id, x, y, 0)
      else
        $game_map.setup(map_id) if $game_map
        $game_player.moveto(x, y)
      end
      nil
    end

    def common_event(action)
      raise ArgumentError, 'the game has no event queue' unless $game_temp

      id = action.fetch('id').to_i
      $game_temp.reserve_common_event(id)
      nil
    end

    def save(action)
      slot = action.fetch('slot').to_i
      raise ArgumentError, 'the game cannot save right now' unless defined?(DataManager) && DataManager.respond_to?(:save_game)

      DataManager.save_game(slot)
      nil
    end

    # ---- recollections -----------------------------------------------------

    # Turns on every switch that gates a recollection event, so a gallery room
    # that normally unlocks entries one by one opens completely.
    def unlock_recall(action)
      map_id = action['map_id']&.to_i || recall_maps.first&.fetch('id', nil)
      raise ArgumentError, 'this game has no recollection room' unless map_id

      switches = recall_switches(map_id)
      raise ArgumentError, 'no switch-gated recollection events were found' if switches.empty?

      switches.each { |id| $game_switches[id] = true }
      refresh_map
      nil
    end

    # A recollection entry is an event page that only shows up once a switch is
    # on and that plays a common event. Scanning the map is enough: the room is
    # a plain map, not a special scene.
    def recall_switches(map_id)
      map = load_map(map_id)
      return [] unless map

      map.events.each_value.flat_map do |event|
        event.pages.filter_map do |page|
          switch = page_switch(page)
          next unless switch
          next unless page.list.any? { |command| command.code == CALL_COMMON_EVENT }

          switch
        end
      end.uniq.sort
    end

    def recall_maps
      return [] unless $data_mapinfos

      # RGSS3 keeps the map list in a Hash keyed by map id; RGSS1/2 use an Array
      # whose index is the map id.
      entries = $data_mapinfos.is_a?(Hash) ? $data_mapinfos.to_a : $data_mapinfos.each_with_index.to_a
      entries.filter_map do |id, info|
        next unless info && info.name.to_s.match?(RECALL_NAME)

        { 'id' => id.to_i, 'name' => info.name.to_s }
      end.sort_by { |entry| entry['id'] }
    end

    def page_switch(page)
      condition = page.condition
      return condition.switch1_id if condition.switch1_valid && condition.switch1_id.to_i.positive?
      return condition.switch2_id if condition.switch2_valid && condition.switch2_id.to_i.positive?

      nil
    end

    def load_map(map_id)
      path = map_path(map_id)
      path ? load_data(path) : nil
    end

    def map_path(map_id)
      MAP_EXTENSIONS.each do |extension|
        candidate = format('Data/Map%03d.%s', map_id, extension)
        return candidate if File.file?(candidate)
      end
      nil
    end

    # ---- recollection gallery ----------------------------------------------

    # Command codes a recollection uses to build its scene. RGSS keeps them
    # identical across XP, VX and VX Ace, so one reader covers all three.
    SHOW_PICTURE = 231
    ERASE_PICTURE = 235
    PLAY_BGM = 241
    PLAY_BGS = 245
    PLAY_SE = 250
    FRAME_RATE = 60.0
    MINIMUM_HOLD = 1.2
    SE_LIMIT = 8
    MEDIA_EXTENSIONS = %w[png jpg jpeg bmp ogg mp3 wav mid midi].freeze

    # Lists the recollection entries of a gallery map together with the scene
    # each one plays: the pictures in order, the audio around them and how long
    # every picture stays on screen. The dashboard turns that into a CG gallery
    # that behaves like the recollection room instead of a flat file list.
    def gallery(query)
      map_id = query['map_id']&.to_i || recall_maps.first&.fetch('id', nil)
      return { 'map_id' => nil, 'map_name' => nil, 'entries' => [] } unless map_id

      map = load_map(map_id)
      return { 'map_id' => map_id, 'map_name' => map_info_name(map_id), 'entries' => [] } unless map

      common = load_common_events
      entries = map.events.values.flat_map do |event|
        event.pages.filter_map do |page|
          switch = page_switch(page)
          next unless switch

          calls = page.list.select { |command| command.code == CALL_COMMON_EVENT }
                           .map { |command| command.parameters[0].to_i }
          next if calls.empty?

          gallery_entry(event, page, switch, calls, common)
        end
      end
      {
        'map_id' => map_id,
        'map_name' => map_info_name(map_id),
        'entries' => entries.sort_by { |entry| [entry['switch'], entry['event_id']] }
      }
    end

    def gallery_entry(event, page, switch, calls, common)
      prompt = page.list.select { |command| command.code == 401 }
                        .map { |command| command.parameters[0].to_s }
                        .join
                        .strip
      timeline = gallery_timeline(calls.flat_map { |id| common[id] || [] })
      name = event.name.to_s.strip
      {
        'switch' => switch,
        'event_id' => event.id,
        'common_events' => calls,
        'title' => name.empty? ? first_line(prompt) : name,
        'prompt' => prompt,
        'unlocked' => $game_switches[switch] ? true : false,
        'pictures' => gallery_pictures(timeline),
        'audio' => gallery_audio(timeline),
        'timeline' => timeline
      }
    end

    def first_line(text)
      line = text.to_s.split(/\R/).first.to_s.strip
      line.empty? ? '未命名回想' : line
    end

    # Walks the commands the way the interpreter does: a show-picture opens a
    # frame, an erase closes it, and the frame lasts as many commands as the
    # scene spends before the next change, counted at 60 commands per second.
    def gallery_timeline(commands)
      frames = []
      bgm = nil
      bgs = nil
      current = nil
      pending = []
      spent = 0

      flush = lambda do
        return unless current

        current['hold'] = spent.to_f / FRAME_RATE
        frames << current
      end

      commands.each do |command|
        spent += 1
        case command.code
        when PLAY_BGM then bgm = gallery_sound('Audio/BGM', command.parameters[0])
        when PLAY_BGS then bgs = gallery_sound('Audio/BGS', command.parameters[0])
        when PLAY_SE
          sound = gallery_sound('Audio/SE', command.parameters[0])
          pending << sound if sound
        when SHOW_PICTURE
          flush.call
          spent = 0
          name = command.parameters[1].to_s
          current = {
            'name' => name,
            'path' => media_path('Graphics/Pictures', name),
            'hold' => 0.0,
            'bgm' => bgm,
            'bgs' => bgs,
            'se' => pending.shift(SE_LIMIT)
          }
        when ERASE_PICTURE
          flush.call
          spent = 0
          current = nil
        end
      end
      flush.call
      frames.each { |frame| frame['hold'] = MINIMUM_HOLD if frame['hold'] < MINIMUM_HOLD }
      frames
    end

    def gallery_pictures(timeline)
      timeline.filter_map do |frame|
        next unless frame['path']

        { 'name' => frame['name'], 'path' => frame['path'] }
      end.uniq { |picture| picture['name'] }
    end

    def gallery_audio(timeline)
      bgm = timeline.filter_map { |frame| frame['bgm'] }.uniq { |sound| sound['name'] }
      bgs = timeline.filter_map { |frame| frame['bgs'] }.uniq { |sound| sound['name'] }
      se = timeline.flat_map { |frame| frame['se'] }.uniq { |sound| sound['name'] }
      {
        'bgm' => bgm,
        'bgs' => bgs,
        'se' => se,
        'frames' => timeline.length,
        'scored' => !(bgm.empty? && bgs.empty? && se.empty?),
        'pictures' => timeline.count { |frame| frame['path'] }
      }
    end

    def gallery_sound(directory, audio)
      name = audio.respond_to?(:name) ? audio.name.to_s : audio.to_s
      return nil if name.strip.empty?

      { 'name' => name, 'path' => media_path(directory, name) }
    end

    # Resolves a resource name to the file the game actually ships: RGSS names
    # carry no extension, so the extension has to be probed.
    def media_path(directory, name)
      return nil if name.to_s.strip.empty?

      extensions = name.to_s.include?('.') ? [''] : MEDIA_EXTENSIONS
      extensions.each do |extension|
        candidate = extension.empty? ? "#{directory}/#{name}" : "#{directory}/#{name}.#{extension}"
        return candidate if File.file?(candidate)
      end
      nil
    end

    def load_common_events
      MAP_EXTENSIONS.each do |extension|
        path = "Data/CommonEvents.#{extension}"
        next unless File.file?(path)

        list = load_data(path)
        return list.each_with_object({}) do |event, index|
          index[event.id] = event.list if event
        end
      end
      {}
    end

    def map_info_name(map_id)
      infos = $data_mapinfos
      return nil unless infos

      info = infos[map_id]
      info && info.name.to_s
    end

    # ---- debugging ---------------------------------------------------------

    # Runs arbitrary Ruby inside the game process and keeps the value for the
    # next trainer report. This is the escape hatch the debug menu never had:
    # any object, any setter, any engine method, from the same call the player
    # already uses to move.
    def evaluate(action)
      code = action.fetch('code').to_s
      raise ArgumentError, 'send some Ruby to evaluate' if code.strip.empty?

      @last_result = run(code)
      nil
    end

    # A stdout replacement that needs no library: mkxp-z ships a trimmed load
    # path, so `require 'stringio'` and `require 'timeout'` are not available
    # inside the game process.
    class Sink
      attr_reader :text

      def initialize
        @text = +''
      end

      def <<(value)
        @text << value.to_s
        self
      end

      def write(*values)
        values.each { |value| @text << value.to_s }
        values.sum { |value| value.to_s.length }
      end

      def print(*values)
        write(*values)
        nil
      end

      def puts(*values)
        values = [''] if values.empty?
        values.each { |value| @text << value.to_s << "\n" }
        nil
      end

      def printf(format, *values)
        write(format(format, *values))
        nil
      end

      def flush
        self
      end

      def sync
        true
      end

      def sync=(value)
        value
      end
    end

    # Runs inline in the game loop. There is no watchdog: a blocking expression
    # blocks the frame it was asked from, exactly like the debug console of the
    # original engine, and the caller keeps control of what it sends.
    def run(code)
      buffer = Sink.new
      previous = $stdout
      $stdout = buffer
      begin
        value = eval(code, TOPLEVEL_BINDING, 'trainer', 1)
        { 'value' => describe(value), 'output' => clip(buffer.text), 'error' => nil }
      rescue Exception => error # rubocop:disable Lint/RescueException - the trainer reports everything
        { 'value' => nil, 'output' => clip(buffer.text), 'error' => "#{error.class}: #{error.message}" }
      ensure
        $stdout = previous
      end
    end

    def describe(value)
      text = value.inspect
      text.length > OUTPUT_LIMIT ? "#{text[0, OUTPUT_LIMIT]}…" : text
    rescue StandardError
      value.class.name
    end

    def clip(text)
      text.length > OUTPUT_LIMIT ? "#{text[0, OUTPUT_LIMIT]}…" : text
    end

    # The stock debug scene paints every switch into a single bitmap, one row
    # per entry. A long game (BLACK SOULS has 1520 switches) asks the GPU for a
    # 36480 px tall texture, which phones reject with "Texture dimensions
    # [456, 36480] exceed hardware capabilities" and then block the whole game
    # behind a modal error. Refuse up front instead of crashing the engine.
    DEBUG_ROW_HEIGHT = 24
    DEBUG_TEXTURE_LIMIT = 4096

    def open_debug
      raise ArgumentError, 'this game has no debug scene' unless Object.const_defined?(:Scene_Debug)

      height = switch_total * DEBUG_ROW_HEIGHT
      if height > DEBUG_TEXTURE_LIMIT
        raise ArgumentError, format(
          'this game draws all %d switches in one %d px image, which this GPU cannot hold; ' \
          'use the flags API or the trainer switches form instead', switch_total, height)
      end

      LilycoCompat.goto(Scene_Debug)
      nil
    end

    # ---- shared helpers ----------------------------------------------------

    def switch_total
      $data_system ? $data_system.switches.size - 1 : 0
    end

    def variable_total
      $data_system ? $data_system.variables.size - 1 : 0
    end

    def party_state
      return [] unless $game_party

      $game_party.members.map do |actor|
        { 'id' => actor.id, 'name' => actor.name, 'level' => actor.level,
          'hp' => actor.hp, 'max_hp' => actor.mhp, 'mp' => actor.mp, 'max_mp' => actor.mmp }
      end
    end

    def refresh_map
      $game_map.need_refresh = true if $game_map
    end

    def truthy(value)
      value == true || value == 1 || value == 'true'
    end
  end
end
