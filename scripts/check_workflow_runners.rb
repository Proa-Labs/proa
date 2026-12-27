#!/usr/bin/env ruby
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# actionlint accepts self-hosted labels and dynamic expressions. Keep runner
# selection visible in the PR, including every entry in the CLI release matrix.
require "yaml"

hosted = %w[ubuntu-24.04 ubuntu-24.04-arm macos-15 macos-15-intel windows-latest windows-11-arm]
paths = ARGV.empty? ? Dir[".github/workflows/*.{yml,yaml}"] : ARGV
abort "No workflows found" if paths.empty?
paths.each do |path|
  YAML.safe_load_file(path).fetch("jobs").each do |name, job|
    runner = job.fetch("runs-on")
    labels = [runner]
    if runner == '${{ matrix.runner }}'
      matrix = job.fetch("strategy").fetch("matrix")
      unless matrix.keys == ["include"] && !matrix["include"].empty?
        abort "#{path} (#{name}): expected an explicit list of runner configurations"
      end
      labels = matrix["include"].map { |entry| entry.fetch("runner") }
    end
    labels.each do |label|
      abort "#{path} (#{name}): unexpected runner #{label.inspect}" unless hosted.include?(label)
    end
  end
end
puts "Checked GitHub-hosted runners in #{paths.size} workflows."
