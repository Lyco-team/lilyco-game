module LilycoRuntimeLease
  file = File.join(ENV['LILYCO_GAME_SESSION'] || __dir__, 'runtime.lock')
  LOCK = File.open(file, File::RDWR | File::CREAT, 0o600)
  LOCK.close_on_exec = true
  abort 'Another MKXP runtime already owns this Lilyco session' unless LOCK.flock(File::LOCK_EX | File::LOCK_NB)
end
