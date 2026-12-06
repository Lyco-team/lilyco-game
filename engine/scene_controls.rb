module LilycoGame
  module Semantic
    WINDOW_HANDLERS = {
      pageup: ['previous_actor', 'Previous actor or page'],
      pagedown: ['next_actor', 'Next actor or page'],
      change_window: ['switch_recipe_view', 'Switch recipe view'],
      party_on_actor: ['battle_party_commands', 'Open party battle commands'],
      a: ['alternate_action', 'Run the window alternate action'],
      x: ['secondary_action', 'Run the window secondary action']
    }.freeze
    SCENE_GROUPS = {
      'Scene_Title' => 'title', 'Scene_Gameover' => 'gameover',
      'Scene_Map' => 'map', 'Scene_Battle' => 'battle', 'Scene_Name' => 'name',
      'Scene_Save' => 'save', 'Scene_Load' => 'load', 'Scene_Shop' => 'shop',
      'Scene_ItemSynthesis' => 'crafting', 'Scene_Item_Keep' => 'storage',
      'Scene_ShortMove' => 'travel', 'Scene_EditPartner' => 'partner',
      'Scene_Igr' => 'history', 'Scene_VolConfig' => 'settings',
      'Scene_Debug' => 'development', 'Scene_MaterialCheck' => 'development',
      'Scene_MenuBase' => 'base', 'Scene_File' => 'base', 'Scene_ItemBase' => 'base'
    }.freeze
    VOLUME_READERS = { all: :bgm_vol, bgm: :bgm_vol, bgs: :bgs_vol, se: :se_vol, me: :me_vol }.freeze

    module_function

    def scene_group(name)
      SCENE_GROUPS.fetch(name.to_s.split('::').last, 'menu')
    end

    def scene_inventory
      current = LilycoCompat.scene
      scenes = ObjectSpace.each_object(Class).filter_map do |klass|
        name = MODULE_NAME.bind_call(klass)
        next unless name && klass < LilycoCompat.scene_base && !name.start_with?('Lilyco')
        { 'name' => name, 'family' => scene_group(name), 'active' => current&.class == klass }
      end
      { 'scenes' => scenes.sort_by { |entry| entry['name'] } }
    end

    def command(target, code, label, &handler)
      [{ 'id' => "#{target}:#{code}", 'target' => target, 'code' => code, 'label' => label }, handler]
    end

    def controls(scene, active = windows(scene))
      return [] unless scene
      active.flat_map { |key, window| window_controls(key, window) } + scene_controls(scene)
    end

    def window_controls(key, window)
      out = WINDOW_HANDLERS.filter_map do |event, (code, label)|
        method = "process_#{event}"
        next unless window.respond_to?(:handle?, true) && window.send(:handle?, event) && window.respond_to?(method, true)
        command(key, code, label) { window.send(method); nil }
      end
      case window.class.name
      when 'Window_Status'
        add_native_control(out, window, key, 'next_status_page', 'Next status page', :turn_page_down)
        add_native_control(out, window, key, 'previous_status_page', 'Previous status page', :turn_page_up)
      when 'Window_NameInput_Command', 'Window_NameInput_Char'
        add_native_control(out, window, key, 'delete_character', 'Delete a character', :process_back)
      when 'Window_B_Confirm'
        if defined?(B_CONFIRM::TROK) && B_CONFIRM::TROK
          out << command(key, 'switch_battlers', 'Switch between party and enemies') { pulse_widget(window, :L) }
        end
      when 'Window_SkillList'
        if defined?(AB_SSS2::SSTI) && window.handle?(:sh_pss2) && window.item &&
          !AB_SSS2::SSTI.include?(window.instance_variable_get(:@stype_id)) && !window.item.seal_seal?
          out << command(key, 'toggle_skill_seal', 'Toggle skill availability') { window.call_handler(:sh_pss2); nil }
        end
      end
      out
    end

    def add_native_control(out, receiver, target, code, label, method)
      return unless receiver.respond_to?(method, true)
      out << command(target, code, label) { receiver.send(method); nil }
    end

    def scene_controls(scene)
      target = "scene:#{scene.object_id}"
      out = []
      case scene_group(scene.class.name)
      when 'history'
        if scene.instance_variable_get(:@igr_window)
          add_native_control(out, scene, target, 'next_history_page', 'Next history page', :page_plus)
          add_native_control(out, scene, target, 'previous_history_page', 'Previous history page', :page_minus)
          add_native_control(out, scene, target, 'reverse_history', 'Reverse history order', :page_reverse)
          add_native_control(out, scene, target, 'close_history', 'Close history', :return_scene)
        end
      when 'gameover'
        add_native_control(out, scene, target, 'return_to_title', 'Return to title', :goto_title)
      when 'development'
        if scene.class.name == 'Scene_MaterialCheck' && scene.instance_variable_get(:@check_start)
          out << command(target, 'return_to_title', 'Return to title') { LilycoCompat.goto(Scene_Title); nil }
        end
      when 'shop'
        out.concat(shop_controls(scene, target))
      when 'map'
        out.concat(qte_controls)
      when 'battle'
        out.concat(battle_controls(scene, target))
      end
      out
    end

    def shop_controls(scene, target)
      out = []
      number = scene.instance_variable_get(:@number_window)
      if number && !number.active
        add_native_control(out, scene, target, 'switch_shop_inventory', 'Switch shop inventory', :item_keep_mode_change)
      end
      status = scene.instance_variable_get(:@status_window)
      return out unless status && !status.disposed? && status.visible && status.respond_to?(:update_page, true)
      if status.send(:page_max) > 1
        out << command(target, 'next_shop_status_page', 'Next shop comparison page') { pulse_widget(status, :A) }
      end
      item = status.instance_variable_get(:@item)
      if defined?(EasyCompose::SID) && item.is_a?(RPG::EquipItem) && $game_switches[EasyCompose::SID]
        out << command(target, 'switch_shop_comparison', 'Switch shop comparison view') { pulse_widget(status, EasyCompose::Key) }
      end
      out
    end

    def qte_controls
      interpreter = $game_map&.interpreter
      event = interpreter.qte_event if interpreter&.respond_to?(:qte_event)
      return [] unless event && !event[:flag] && !@qte_pending
      keys = event[:keys].select { |key| key.is_a?(Symbol) && event[:states][key].to_i > 0 }
      keys = keys.first(1) if event[:order]
      keys.uniq.map do |key|
        command("qte:#{event.object_id}", "qte_#{key.to_s.downcase}", "Respond to timing prompt: #{key}") do
          @qte_pending = [event, key]
          nil
        end
      end
    end

    def with_qte_response(event)
      pending = @qte_pending
      @qte_pending = nil
      return yield unless pending && pending.first.equal?(event)
      LilycoGame.with_pulse(pending.last) { yield }
    end

    def battle_controls(scene, target)
      out = []
      detail = scene.instance_variable_get(:@b_confirm_detail_window)
      if detail && !detail.disposed? && !detail.end_flag
        out << command(target, 'next_battle_detail', 'Switch battle details') { pulse_widget(detail, :RIGHT) }
        out << command(target, 'close_battle_detail', 'Close battle details') { pulse_widget(detail, :B) }
      end
      indicator = scene.instance_variable_get(:@hit_indicator)
      if scene.instance_variable_get(:@btnactive) && indicator && !@timed_hit.equal?(indicator)
        out << command("#{target}:#{indicator.object_id}", 'time_attack', 'Respond at the next valid attack timing') do
          @timed_hit = indicator
          nil
        end
      end
      out.concat(combo_controls(scene, target))
    end

    def combo_controls(scene, target)
      skill = scene.instance_variable_get(:@current_combo_skill)
      window = scene.instance_variable_get(:@input_combo_skill_window)
      return [] unless window&.visible && skill&.respond_to?(:combo_skill) &&
        scene.instance_variable_get(:@input_combo_skill_counter).to_i > 0 &&
        scene.instance_variable_get(:@total_combo_skills).to_i < skill.combo_max
      skill.combo_skill.filter_map do |button, id|
        entry = $data_skills[id]
        next unless entry && scene.instance_variable_get(:@subject)&.usable?(entry)
        command("#{target}:#{skill.id}", "combo_skill_#{id}_#{button}", entry.name) do
          scene.send(:check_input_combo_skill, button)
          nil
        end
      end
    end

    def with_timed_attack(scene)
      indicator = scene.instance_variable_get(:@hit_indicator)
      @timed_hit = nil unless indicator.equal?(@timed_hit) && scene.instance_variable_get(:@btnactive)
      return yield unless @timed_hit && indicator.hit?
      @timed_hit = nil
      LilycoGame.with_pulse(scene.hskill.btn) { yield }
    end

    def invoke(scene, id)
      control = controls(scene).find { |item, _handler| item['id'] == id }
      return 'That scene control is no longer available' unless control
      control.last.call
    end

    def pulse_widget(window, button)
      LilycoGame.with_pulse(button) { window.update }
      nil
    end

    def storage_window?(window)
      window.class.name == 'Window_IKInput'
    end

    def numeric_prompt?(window)
      LilycoCompat.kind?(window, :Window_NumberInput)
    end

    def number_limit(window, field)
      klass = window.class
      klass.class_variable_get(field) if klass.class_variable_defined?(field)
    end

    def prompt_quantity(window)
      digits = window.instance_variable_get(:@digits_max)
      return unless digits
      { 'minimum' => number_limit(window, :@@min) || 0,
        'maximum' => number_limit(window, :@@max) || (10 ** digits) - 1,
        'value' => window.instance_variable_get(:@number) }
    end

    def modal_widget?(window)
      storage_window?(window) || window.class.name == 'Window_B_Confirm'
    end

    def ready_widget?(window)
      return window.visible if storage_window?(window)
      window.active && !(window.class.name == 'Window_B_Confirm' && window.end_flag)
    end

    def confirm_widget(window)
      return pulse_widget(window, :C) if modal_widget?(window)
      window.send(:process_ok)
      nil
    end

    def cancel_widget(window)
      return pulse_widget(window, :B) if modal_widget?(window)
      window.send(:process_cancel)
      nil
    end

    def storage_quantity(window)
      item = window.item_window.item
      return unless item
      held = $game_party.item_number(item)
      stored = $game_party.item_keep_number(item)
      minimum = -[stored, [$game_party.max_item_number(item) - held, 0].max].min
      maximum = [held, [$game_party.max_item_keep_number(item) - stored, 0].max].min
      { 'minimum' => minimum, 'maximum' => maximum, 'value' => window.number }
    end

    def volume_reader(window)
      return unless window.class.name.end_with?('::Window_VolConfig')
      VOLUME_READERS[window.current_symbol]
    end

    def change_number(window, value, bounds)
      value = value.to_i
      if volume_reader(window)
        window.send(:vol_add, window.index, value - bounds.fetch('value'))
      else
        window.instance_variable_set(:@number, value)
        window.refresh
      end
    end

    def widget_item(window, index)
      return unless window.class.name == 'Window_B_Confirm'
      if window.display_mode == 1
        $game_troop.unhidden_members[index]
      else
        members = B_CONFIRM::PTMT ? $game_party.all_members : $game_party.members
        members[index]
      end
    end

    def widget_item_enabled?(window, item)
      return window.display_mode == 1 ? B_CONFIRM::TRDT : B_CONFIRM::PTDT if window.class.name == 'Window_B_Confirm'
      return true unless window.respond_to?(:enable?, true)
      enable = window.method(:enable?)
      enable.arity == 1 ? !!enable.call(item) : true
    end
  end
end

module LilycoMapTiming
  def update_qte_logic
    LilycoGame::Semantic.with_qte_response(@qte_event) { super }
  end
end

module LilycoBattleTiming
  def btn_pressed
    LilycoGame::Semantic.with_timed_attack(self) { super }
  end
end

module LilycoNumberPrompt
  def start
    # The optional range patch expects its class variables to have been initialized.
    unless Window_NumberInput.class_variable_defined?(:@@min) && Window_NumberInput.class_variable_defined?(:@@max)
      Window_NumberInput.set_range(0, 10 ** LilycoCompat.input_digits - 1)
    end
    super
  end
end

# Each patch only applies to games that actually ship the class and method.
LilycoCompat.hook('map timing') do
  raise NameError, 'Game_Interpreter#update_qte_logic' unless
    defined?(Game_Interpreter) && Game_Interpreter.method_defined?(:update_qte_logic)
  Game_Interpreter.prepend(LilycoMapTiming) unless Game_Interpreter.include?(LilycoMapTiming)
end

LilycoCompat.hook('battle timing') do
  raise NameError, 'Scene_Battle#btn_pressed' unless
    defined?(Scene_Battle) && Scene_Battle.method_defined?(:btn_pressed)
  Scene_Battle.prepend(LilycoBattleTiming) unless Scene_Battle.include?(LilycoBattleTiming)
end

LilycoCompat.hook('number prompt') do
  raise NameError, 'Window_NumberInput.set_range' unless
    defined?(Window_NumberInput) && Window_NumberInput.respond_to?(:set_range)
  Window_NumberInput.prepend(LilycoNumberPrompt) unless Window_NumberInput.include?(LilycoNumberPrompt)
end
