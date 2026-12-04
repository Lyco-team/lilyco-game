module LilycoRuntimeLease
  file = File.join(ENV.fetch('LILYCO_BLACKSOULS_SESSION'), 'runtime.lock')
  LOCK = File.open(file, File::RDWR | File::CREAT, 0o600)
  LOCK.close_on_exec = true
  abort 'Another MKXP runtime already owns this Lilyco session' unless LOCK.flock(File::LOCK_EX | File::LOCK_NB)
end
