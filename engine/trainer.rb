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

    def open_debug
      raise ArgumentError, 'this game has no debug scene' unless Object.const_defined?(:Scene_Debug)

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
