import { invoke } from '@tauri-apps/api/core'
import type { Config, Values } from './types'

export const MAX_PROFILE_BYTES = 256 * 1024

export interface ProfileSummary {
  id: string
  name: string
  createdAt: number
  updatedAt: number
  active: boolean
  settingCount: number
}

export interface ProfileListResult {
  activeId: string | null
  profiles: ProfileSummary[]
}

export interface SelectProfileResult {
  activeId: string
  name: string
  config: Config
  settings: Values
}

export function listProfiles(): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('list_profiles')
}

export function createProfile(name: string, config: Config): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('create_profile', { name, config })
}

export function renameProfile(id: string, name: string): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('rename_profile', { id, name })
}

export function selectProfile(id: string, config: Config): Promise<SelectProfileResult> {
  return invoke<SelectProfileResult>('select_profile', { id, config })
}

export function deleteProfile(id: string): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('delete_profile', { id })
}

export function exportProfile(id: string): Promise<string> {
  return invoke<string>('export_profile', { id })
}

export function importProfileFromJson(json: string): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('import_profile', { json, path: null })
}

export function importProfileFromPath(path: string): Promise<ProfileListResult> {
  return invoke<ProfileListResult>('import_profile', { json: null, path })
}
