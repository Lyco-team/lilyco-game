# Postload extension for the live RGSS3 interpreter.
module LilycoGame
  module Semantic
    DIRECTIONS = LilycoGame::DIRECTIONS
    OFFSETS = { 2 => [0, 1], 4 => [-1, 0], 6 => [1, 0], 8 => [0, -1] }.freeze
    MENU_LIMIT = 256
    EVENT_RADIUS = 8
    EVENT_PAGE_SIZE = 32
    ROUTE_BUDGET = 4096
    MODULE_NAME = Module.instance_method(:name)
    INSTANCE_METHOD = Module.instance_method(:instance_method)

    module_function

    def observation
      scene = LilycoCompat.scene
      active = windows(scene)
      commands = controls(scene, active).map(&:first)
      {
        'state' => LilycoGame.snapshot,
        'actions' => actions(scene, active, commands),
        'windows' => observed_windows(scene, active),
        'controls' => commands,
        'dialogue' => dialogue_state,
        'battle' => battle_state(scene),
        'world' => world(scene),
        'party' => party
      }
    end

    def actions(scene, active, commands)
      result = []
      if map_ready?(scene)
        result.concat(%w[move interact])
        result << 'open_menu' unless $game_system.menu_disabled
      end
      result << 'hold_move' if map_input_ready?(scene)
      result << 'advance_dialogue' if dialogue_ready?
      result << 'select' if active.any? { |_key, window| accepts_ok?(window) }
      result << 'cancel' if active.any? { |_key, window| accepts_cancel?(window) }
      result << 'focus' if active.any? { |_key, window| option_count(window).positive? }
      result << 'invoke' unless commands.empty?
      result.concat(%w[select cancel]) if file_scene?(scene)
      result << 'set_number' if active.any? { |_key, window| number_state(window) }
      result << 'enter_text' if LilycoCompat.kind?(scene, :Scene_Name) && scene.instance_variable_get(:@edit_window)
      result
    end

    def act(action)
      scene = LilycoCompat.scene
      error = case action.fetch('action')
      when 'move' then move(scene, action['direction'])
      when 'hold_move' then LilycoGame.hold_move(scene, action['direction'])
      when 'interact' then interact(scene, action['event_id'])
      when 'open_menu' then open_menu(scene)
      when 'advance_dialogue' then advance_dialogue
      when 'invoke' then invoke(scene, action['control'])
      when 'select', 'cancel', 'set_number', 'focus' then file_scene?(scene) ? use_files(scene, action) : use_window(scene, action)
      when 'enter_text' then LilycoGame.submit_name(action['text'])
      else 'Unknown semantic action'
      end
      result(error)
    rescue StandardError => error
      warn("[lilyco] semantic action failed: #{error.class}: #{error.message}")
      result('The running game rejected the action')
    end

    def result(error, settling: false)
      { 'accepted' => error.nil?, 'reason' => error, 'settling' => settling, 'observation' => observation }
    end

    def map_ready?(scene)
      map_input_ready?(scene) && !$game_player.moving? && $game_player.movable?
    end

    def map_input_ready?(scene)
      LilycoCompat.kind?(scene, :Scene_Map) && $game_player && $game_map &&
        !$game_map.interpreter.running? && !LilycoCompat.message_busy?
    end

    def move(scene, direction)
      return 'The player cannot move right now' unless map_ready?(scene)
      facing = DIRECTIONS[direction]
      return 'Unknown map direction' unless facing
      x, y = $game_player.x, $game_player.y
      return 'The adjacent tile is blocked' unless $game_player.passable?(x, y, facing)
      $game_player.move_straight(facing)
      return 'The game did not move the player' if x == $game_player.x && y == $game_player.y
      nil
    end

    def open_menu(scene)
      return 'The game menu is not available' unless map_ready?(scene) && !$game_system.menu_disabled
      scene.send(:call_menu)
      nil
    end

    def active_event?(event)
      !event.instance_variable_get(:@erased) && !!event.list
    end

    def face_event(id)
      event = $game_map.events[id.to_i]
      return false unless event && active_event?(event)
      return true if event.pos?($game_player.x, $game_player.y) && !event.normal_priority?
      return false unless event.normal_priority?
      found = OFFSETS.keys.find do |direction|
        x = $game_map.round_x_with_direction($game_player.x, direction)
        y = $game_map.round_y_with_direction($game_player.y, direction)
        # Apply the game's first matching event order, including counter tiles.
        first = eligible_front(x, y)
        if !first && $game_map.counter?(x, y)
          first = eligible_front($game_map.round_x_with_direction(x, direction),
                                 $game_map.round_y_with_direction(y, direction))
        end
        first && first.id == event.id
      end
      return false unless found
      # A same-tile action has priority over events in front of the player.
      return false if $game_map.events_xy($game_player.x, $game_player.y).any? do |other|
        active_event?(other) && !other.normal_priority? && other.trigger == 0
      end
      $game_player.set_direction(found)
      $game_player.direction == found
    end

    def eligible_front(x, y)
      $game_map.events_xy(x, y).find do |event|
        active_event?(event) && event.normal_priority? && [0, 1, 2].include?(event.trigger)
      end
    end

    def interact(scene, id)
      return 'The player cannot interact right now' unless map_ready?(scene)
      return 'This event is out of reach or unavailable' if id && !face_event(id)
      return 'There is no action event in reach' unless $game_player.check_action_event
      nil
    end

    def with_dialogue(window)
      @pause = window
      yield
    ensure
      @ready_to_advance = nil if @pause.equal?(window)
      @pause = nil if @pause.equal?(window)
    end

    def advance_dialogue
      return 'There is no dialogue page awaiting acknowledgement' unless dialogue_ready?
      @ready_to_advance = @pause
      nil
    end

    def dialogue_ready?
      @pause && !@pause.disposed? && !@ready_to_advance.equal?(@pause)
    end

    def dialogue_state
      return unless LilycoCompat.message_busy?
      { 'text' => LilycoCompat.message_text, 'choices' => LilycoCompat.message_choices,
        'can_advance' => !!dialogue_ready? }
    end

    def battle_state(scene)
      return unless LilycoCompat.kind?(scene, :Scene_Battle) && defined?(BattleManager)
      log = scene.instance_variable_get(:@log_window)&.instance_variable_get(:@lines)
      { 'phase' => BattleManager.instance_variable_get(:@phase)&.to_s,
        'actor_id' => BattleManager.actor&.id, 'log' => Array(log).last(12).map(&:to_s) }
    end

    def take_dialogue(window)
      return false unless @ready_to_advance.equal?(window)
      @ready_to_advance = nil
      true
    end

    def file_scene?(scene)
      (LilycoCompat.kind?(scene, :Scene_Save) || LilycoCompat.kind?(scene, :Scene_Load)) &&
        scene.instance_variable_get(:@savefile_windows).is_a?(Array)
    end

    def observed_windows(scene, active)
      found = active.map { |key, window| window_state(key, window) }
      found << file_state(scene) if file_scene?(scene)
      found
    end

    def file_state(scene, offset = 0)
      slots = scene.instance_variable_get(:@savefile_windows)
      saving = LilycoCompat.kind?(scene, :Scene_Save)
      options = (offset...[offset + MENU_LIMIT, slots.size].min).map { |index| file_option(saving, index) }
      { 'id' => "files:#{scene.object_id}", 'kind' => scene.class.name,
        'selected' => scene.instance_variable_get(:@index), 'can_select' => true,
        'can_cancel' => true, 'number' => nil, 'options' => options,
        'total' => slots.size, 'next' => next_page(offset, slots.size) }
    end

    def file_option(saving, index)
      loadable = !!DataManager.load_header(index)
      occupied = loadable || (saving && DataManager.respond_to?(:make_filename) && File.exist?(DataManager.make_filename(index)))
      { 'id' => "slot:#{index}:#{occupied}", 'index' => index,
        'label' => "Save #{index + 1}", 'code' => (occupied ? 'saved' : 'empty'),
        'enabled' => saving || loadable }
    end

    def use_files(scene, action)
      state = file_state(scene)
      return 'That file screen is no longer active' unless state.fetch('id') == action['window']
      if action['action'] == 'cancel'
        scene.send(:on_savefile_cancel)
        return nil
      end
      return 'The file screen requires a slot selection' unless action['action'] == 'select'
      index = action['option'][/\Aslot:(\d+):/, 1]&.to_i
      item = file_option(LilycoCompat.kind?(scene, :Scene_Save), index) if index && index < state.fetch('total')
      item = nil if item && item['id'] != action['option']
      return 'That save slot is no longer available' unless item && item['enabled']
      if LilycoCompat.kind?(scene, :Scene_Save) && item['code'] == 'saved' && !action['overwrite']
        return 'An occupied slot requires explicit overwrite permission'
      end
      scene.instance_variable_set(:@index, item.fetch('index'))
      scene.send(:on_savefile_ok)
      nil
    end

    def windows(scene)
      return [] unless scene
      entries = windows_in(scene)
      entries.uniq { |_key, window| window.object_id }.filter_map do |key, window|
        next unless !window.disposed? && window.visible && window.open? && ready_widget?(window)
        ["#{key}:#{window.object_id}", window]
      end
    end

    def windows_in(owner, depth = 0)
      owner.instance_variables.flat_map do |name|
        key = name.to_s.delete_prefix('@')
        value = owner.instance_variable_get(name)
        if LilycoCompat.kind?(value, :Window_Selectable)
          [[key, value]]
        elsif LilycoCompat.kind?(value, :Window_Message)
          depth.zero? ? windows_in(value, depth + 1) : []
        elsif value.is_a?(Array)
          value.first(MENU_LIMIT).filter_map.with_index do |window, index|
            ["#{key}.#{index}", window] if LilycoCompat.kind?(window, :Window_Selectable)
          end
        elsif numeric_prompt?(value)
          [[key, value]]
        else
          []
        end
      end
    end

    def accepts_ok?(window)
      return true if modal_widget?(window) || numeric_prompt?(window)
      return false if volume_reader(window)
      window.respond_to?(:ok_enabled?, true) && window.send(:ok_enabled?)
    end

    def accepts_cancel?(window)
      return true if modal_widget?(window)
      window.respond_to?(:cancel_enabled?, true) && window.send(:cancel_enabled?)
    end

    def option_count(window)
      window.respond_to?(:item_max) ? [window.item_max.to_i, 0].max : 0
    end

    def list_item(window, index)
      special = widget_item(window, index)
      return special if special
      data = window.instance_variable_get(:@data)
      if data.is_a?(Array)
        return data[index]
      end
      enemies = window.instance_variable_get(:@enemies)
      return enemies[index] if enemies.is_a?(Array)
      if LilycoCompat.kind?(window, :Window_BattleEnemy)
        return $game_troop.alive_members[index]
      end
      if LilycoCompat.kind?(window, :Window_MenuStatus)
        return $game_party.members[index]
      end
      if LilycoCompat.kind?(window, :Window_BattleActor)
        return $game_party.battle_members[index]
      end
      nil
    end

    def option(window, index)
      commands = window.instance_variable_get(:@list)
      command = commands[index] if commands.is_a?(Array)
      if command.is_a?(Hash)
        name = command[:name]
        name = name.first if name.is_a?(Array) && name.first.is_a?(String)
        id = command[:ext] if command[:ext].is_a?(Integer) && command[:ext] >= 0
        return [command[:symbol]&.to_s, name.to_s, command.fetch(:enabled, true), id]
      end
      item = list_item(window, index)
      if item && item.respond_to?(:name)
        id = item.respond_to?(:id) ? item.id : nil
        id = nil unless id.is_a?(Integer)
        return [nil, item.name.to_s, widget_item_enabled?(window, item), id]
      end
      text = LilycoCompat.message_choices[index] if LilycoCompat.kind?(window, :Window_ChoiceList)
      [nil, text || (index + 1).to_s, true, nil]
    end

    def option_at(window, index)
      code, label, enabled, id = option(window, index)
      # Bind selection to the native window and current item identity.
      identity = [index, code, id, label].join(':')
      { 'id' => identity, 'index' => index, 'label' => label,
        'code' => code, 'object_id' => id, 'enabled' => enabled }
    end

    def next_page(offset, total)
      next_offset = offset + MENU_LIMIT
      next_offset if next_offset < total
    end

    def window_state(key, window, offset = 0)
      total = option_count(window)
      options = (offset...[offset + MENU_LIMIT, total].min).map { |index| option_at(window, index) }
      number = number_state(window)
      if offset.zero? && options.empty? && number && accepts_ok?(window)
        options << { 'id' => 'confirm', 'index' => 0, 'label' => 'Confirm quantity', 'code' => 'confirm', 'enabled' => true }
      end
      { 'id' => key, 'kind' => window.class.name, 'selected' => (window.index if window.respond_to?(:index)),
        'can_select' => accepts_ok?(window), 'can_cancel' => accepts_cancel?(window),
        'number' => number, 'options' => options, 'total' => total, 'next' => next_page(offset, total) }
    end

    def window_page(query)
      scene = LilycoCompat.scene
      key, offset = query.values_at('window', 'offset')
      offset = offset.to_i
      return file_state(scene, offset) if file_scene?(scene) && key == "files:#{scene.object_id}"
      entry = windows(scene).find { |id, _window| id == key }
      window_state(*entry, offset) if entry
    end

    def number_state(window)
      if (reader = volume_reader(window))
        { 'minimum' => 0, 'maximum' => 100, 'value' => Audio.public_send(reader) }
      elsif storage_window?(window)
        storage_quantity(window)
      elsif LilycoCompat.kind?(window, :Window_ShopNumber)
        { 'minimum' => 1, 'maximum' => window.instance_variable_get(:@max),
          'value' => window.instance_variable_get(:@number) }
      elsif numeric_prompt?(window)
        prompt_quantity(window)
      end
    end

    def use_window(scene, action)
      entry = windows(scene).find { |key, _window| key == action['window'] }
      return 'That game window is no longer active' unless entry
      _key, window = entry
      case action.fetch('action')
      when 'cancel'
        return 'This window cannot be cancelled' unless accepts_cancel?(window)
        cancel_widget(window)
      when 'set_number'
        bounds, value = number_state(window), action['value']
        return 'This window does not accept that number' unless bounds &&
          value.between?(bounds.fetch('minimum'), bounds.fetch('maximum'))
        change_number(window, value, bounds)
      when 'select', 'focus'
        return select_option(window, action)
      end
      nil
    end

    def select_option(window, action)
      focus = action['action'] == 'focus'
      return 'This window does not accept a selection' unless focus || accepts_ok?(window)
      id = action.fetch('option')
      if id == 'confirm' && !focus && option_count(window).zero? && number_state(window)
        return confirm_widget(window)
      end
      index = id[/\A\d+(?=:)/]&.to_i
      selected = option_at(window, index) if index && index < option_count(window)
      return 'That option has changed or is disabled' unless selected && selected['id'] == id && (focus || selected['enabled'])
      window.select(index)
      return nil if focus
      if !modal_widget?(window) && window.respond_to?(:current_item_enabled?, true) && !window.send(:current_item_enabled?)
        return 'The original game has disabled that option'
      end
      confirm_widget(window)
    end

    def route(query)
      raise ArgumentError, 'Open a map before planning a route' unless LilycoCompat.kind?(LilycoCompat.scene, :Scene_Map)
      start = [$game_player.x, $game_player.y]
      goal = [query.fetch('x').to_i, query.fetch('y').to_i]
      raise ArgumentError, 'Tile outside the current map' unless $game_map.valid?(*goal)

      previous = { start => nil }
      queue = [start]
      cursor = 0
      while cursor < queue.length && previous.size < ROUTE_BUDGET && !previous.key?(goal)
        x, y = current = queue[cursor]
        cursor += 1
        DIRECTIONS.each do |key, direction|
          break if previous.size >= ROUTE_BUDGET
          tile = [$game_map.round_x_with_direction(x, direction), $game_map.round_y_with_direction(y, direction)]
          next if previous.key?(tile) || !$game_player.passable?(x, y, direction)
          previous[tile] = [current, key]
          queue << tile
        end
      end
      path = []
      tile = goal
      while (edge = previous[tile])
        tile, direction = edge
        path << direction
      end
      { 'map_id' => $game_map.map_id, 'reachable' => previous.key?(goal),
        'explored' => previous.size, 'directions' => path.reverse }
    end

    def world(scene)
      return unless LilycoCompat.kind?(scene, :Scene_Map) && $game_player && $game_map
      events = $game_map.events.values.filter_map do |event|
        next unless active_event?(event)
        dx = $game_map.distance_x_from(event.x, $game_player.x) if $game_map.respond_to?(:distance_x_from)
        dy = $game_map.distance_y_from(event.y, $game_player.y) if $game_map.respond_to?(:distance_y_from)
        dx ||= event.x - $game_player.x
        dy ||= event.y - $game_player.y
        distance = dx.abs + dy.abs
        next if distance > EVENT_RADIUS
        definition = event.instance_variable_get(:@event)
        { 'id' => event.id, 'name' => definition&.name, 'x' => event.x, 'y' => event.y,
          'trigger' => event.trigger, 'distance' => distance }
      end
      { 'map_name' => $game_map.display_name, 'facing' => DIRECTIONS.key($game_player.direction),
        'running_event' => $game_map.interpreter.running?,
        'event_id' => ($game_map.interpreter.event_id if $game_map.interpreter.running?),
        'events' => events.sort_by { |event| [event['distance'], event['id']] },
        'message' => LilycoCompat.message_text,
        'choices' => LilycoCompat.message_choices }
    end

    def event_commands(query)
      return unless $game_map
      interpreter = $game_map.interpreter
      event_id = query['event_id']
      if event_id.nil?
        return unless interpreter.running?
        event_id = interpreter.event_id
        list = interpreter.instance_variable_get(:@list)
        cursor = interpreter.instance_variable_get(:@index)
      else
        event_id = event_id.to_i
        list = $game_map.events[event_id]&.list
      end
      return unless list
      offset = query['offset'].to_i
      items = (list.slice(offset, EVENT_PAGE_SIZE) || []).map.with_index(offset) do |command, index|
        { 'index' => index, 'code' => command.code, 'indent' => command.indent,
          'parameters' => event_value(command.parameters) }
      end
      following = offset + items.size
      { 'map_id' => $game_map.map_id, 'event_id' => event_id, 'cursor' => cursor,
        'total' => list.size, 'next' => (following if following < list.size), 'items' => items }
    end

    def event_value(value, depth = 0)
      return { 'type' => value.class.name } if depth >= 4
      case value
      when NilClass, TrueClass, FalseClass, Integer then value
      when Float then value.finite? ? value : value.to_s
      when String then value.encode('UTF-8', invalid: :replace, undef: :replace)[0, 4096]
      when Symbol then value.to_s
      when Array then value.first(32).map { |item| event_value(item, depth + 1) }
      else
        fields = value.instance_variables.first(12).to_h do |field|
          [field.to_s.delete_prefix('@'), event_value(value.instance_variable_get(field), depth + 1)]
        end
        { 'type' => value.class.name, 'fields' => fields }
      end
    end

    def battler(actor)
      { 'name' => actor.name, 'hp' => actor.hp, 'max_hp' => actor.mhp,
        'mp' => actor.mp, 'max_mp' => actor.mmp, 'states' => actor.states.map(&:name) }
    end

    def item_kind(item)
      return 'weapon' if item.is_a?(RPG::Weapon)
      return 'armor' if item.is_a?(RPG::Armor)
      'item'
    end

    def party
      return unless $game_party
      members = $game_party.members.map do |actor|
        battler(actor).merge('id' => actor.id, 'level' => actor.level,
          'skills' => actor.skills.map { |skill| { 'id' => skill.id, 'name' => skill.name } },
          'equipment' => actor.equips.map { |item| item && { 'id' => item.id, 'name' => item.name, 'kind' => item_kind(item) } })
      end
      items = $game_party.all_items.map do |item|
        { 'id' => item.id, 'name' => item.name, 'kind' => item_kind(item), 'count' => $game_party.item_number(item) }
      end
      enemies = $game_party.in_battle && $game_troop ? $game_troop.members.map { |enemy| battler(enemy) } : []
      { 'gold' => $game_party.gold, 'members' => members, 'inventory' => items, 'enemies' => enemies }
    end

    def flags(query)
      kind = query.fetch('kind')
      names = kind == 'switch' ? $data_system.switches : $data_system.variables
      values = kind == 'switch' ? $game_switches : $game_variables
      offset = query['offset'].to_i
      items = (1...names.size).drop(offset).take(100).map do |id|
        value = values[id]
        value = { 'type' => value.class.name } unless value.nil? || value.is_a?(Numeric) ||
          value.is_a?(String) || value == true || value == false
        { 'id' => id, 'name' => names[id], 'value' => value }
      end
      next_offset = offset + items.length
      total = names.size - 1
      { 'items' => items, 'total' => total, 'next' => (next_offset if next_offset < total) }
    end

    def catalog(query)
      records = @methods ||= ObjectSpace.each_object(Module).flat_map do |owner|
        name = MODULE_NAME.bind_call(owner)
        next [] unless name && !name.start_with?('Lilyco')
        methods(owner, name, false) + methods(owner.singleton_class, name, true)
      end.sort_by { |entry| [entry['owner'], entry['singleton'] ? 1 : 0, entry['name']] }
      search = query['search'].to_s.downcase
      matches = records.select { |row| "#{row['owner']} #{row['name']} #{row['script']}".downcase.include?(search) }
      offset = query['offset'].to_i
      items = matches.slice(offset, 100) || []
      next_offset = offset + items.length
      { 'items' => items, 'total' => matches.length, 'next' => (next_offset if next_offset < matches.length) }
    end

    def methods(owner, name, singleton)
      { 'public' => owner.public_instance_methods(false),
        'protected' => owner.protected_instance_methods(false),
        'private' => owner.private_instance_methods(false) }.flat_map do |visibility, locals|
        locals.filter_map do |method_name|
          method = INSTANCE_METHOD.bind_call(owner, method_name)
          source, line = method.source_location
          builtin = name.match?(/\A(?:Game_|Scene_|Window_|RPG::|(?:BattleManager|DataManager|Input|Graphics|Audio)\z)/)
          next unless builtin || source&.match?(/\A\d{3,}(?::|\z)/)
          { 'owner' => name, 'name' => method_name.to_s, 'singleton' => singleton,
            'visibility' => visibility, 'parameters' => method.parameters.map { |kind, arg| [kind.to_s, arg&.to_s] },
            'script' => source, 'line' => line }
        end
      end
    end
  end
end

# Release the native dialogue Fiber at its pause boundary, independent of frame input.
module LilycoDialoguePause
  def input_pause
    return if defined?(M_SKIP) && M_SKIP.respond_to?(:seal) && M_SKIP.seal
    self.pause = true
    wait(defined?(M_SKIP::WAIT) ? M_SKIP::WAIT : 10)
    LilycoGame::Semantic.with_dialogue(self) do
      Fiber.yield until LilycoGame::Semantic.take_dialogue(self) ||
        Input.trigger?(:B) || Input.trigger?(:C) || (defined?(M_SKIP) && M_SKIP.respond_to?(:seal) && M_SKIP.seal)
    end
    if respond_to?(:finish_pause, true)
      finish_pause
    else
      self.pause = false
    end
  end
end

LilycoCompat.hook('dialogue pause') { Window_Message.prepend(LilycoDialoguePause) }
